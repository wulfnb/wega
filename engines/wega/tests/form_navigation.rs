//! Top-level POST forms load only after the browser approves the address.
#![cfg(any(unix, windows))]
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::{ChildStdin, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use wega_protocol::{
    self as protocol, Command as Request, ContentEvent, Event,
    identity::{FrameId, ProcessSessionId, SessionIdentity, TabId},
};

/// Serves `page` for GET /, a scripted document for GET /framed and a result page for
/// everything else; reports raw requests.
fn serve(page: String) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            let mut byte = [0];
            while !data.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).unwrap_or(0) == 0 {
                    break;
                }
                data.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&data).to_string();
            let length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, value)| value.trim().parse().unwrap());
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            if head.starts_with("POST /redirect ") {
                let _ = write!(
                    stream,
                    "HTTP/1.1 303 See Other\r\nLocation: /done\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = seen.send(head + &String::from_utf8_lossy(&body));
                continue;
            }
            let html = if head.starts_with("GET / ") {
                page.clone()
            } else if head.starts_with("GET /framed ") {
                "<script src=/from-the-frame.js></script>".into()
            } else {
                "<title>saved</title><p>saved</p>".into()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                html.len()
            );
            let _ = seen.send(head + &String::from_utf8_lossy(&body));
        }
    });
    (origin, requests)
}

/// A worker showing `url`, connected to a broker session the way the browser connects it.
struct Worker {
    session: wega_network::SessionHandle,
    identity: SessionIdentity,
    stdin: ChildStdin,
    events: mpsc::Receiver<Event>,
    revision: protocol::DocumentRevision,
    _child: wega_platform::process::OwnedProcess,
    _profile: tempfile::TempDir,
}

impl Worker {
    fn wait(&self, predicate: &dyn Fn(&Event) -> bool) -> Event {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let event = self
                .events
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .expect("Worker event deadline");
            if predicate(&event) {
                break event;
            }
        }
    }
    /// Submits the first form and returns what the worker asks the browser for.
    fn submit(&mut self) -> (String, u64) {
        let request = self.identity.command(Request::EvaluateDocument {
            context: protocol::RequestContext {
                document: protocol::DocumentId(0),
                revision: self.revision,
                request: protocol::RequestId(1),
            },
            source: "document.forms[0].submit();true".into(),
        });
        protocol::write(&mut self.stdin, &request).unwrap();
        let Event::Content {
            event: ContentEvent::SubmitForm { url, form },
            ..
        } = self.wait(&|event| {
            matches!(
                event,
                Event::Content {
                    event: ContentEvent::SubmitForm { .. },
                    ..
                }
            )
        })
        else {
            unreachable!()
        };
        (url, form)
    }
    fn close(mut self) {
        protocol::write(&mut self.stdin, &self.identity.command(Request::Shutdown)).unwrap();
        self.wait(&|event| matches!(event, Event::ShutdownComplete));
        drop(self);
        // Otherwise the process can end before the worker's frame file is removed.
        wega_platform::process::wait_for_shutdowns();
    }
}

fn open(source: &str) -> Worker {
    let url = format!("{source}/");
    let profile = tempfile::tempdir().unwrap();
    let broker = wega_network::Broker::new().unwrap();
    let session = broker
        .open_bound_session(
            profile.path().into(),
            wega_network::Policy {
                allow_loopback: true,
                ..Default::default()
            },
        )
        .unwrap();
    session.begin_navigation(&url.parse().unwrap());
    let channels = session.inherited_channels(4).unwrap();
    let (_, token) = session.endpoint();
    let identity = SessionIdentity {
        tab: TabId(6),
        frame: FrameId(1),
        process: ProcessSessionId([6; 16]),
        service: Some(session.identity()),
    };
    let mut command = Command::new(env!("CARGO_BIN_EXE_wega-engine"));
    let launch = wega_platform::launch::PreparedLaunch::development_fixture(&mut command).unwrap();
    let descriptors = launch
        .inherit_broker_channels(&mut command, &channels)
        .unwrap();
    let frames = std::sync::Arc::new(
        wega_platform::FrameStore::create(protocol::MAX_PIXELS * 4)
            .unwrap()
            .into_reader(),
    );
    let frame_fd = launch
        .inherit_frame_file(&mut command, &frames.try_clone_file().unwrap())
        .unwrap();
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let child = launch.spawn(&mut command).unwrap();
    drop(command);
    drop(channels);
    let mut child = wega_platform::process::OwnedProcess::new(child, |_| {});
    // Windows starts the worker suspended; attaching its containment resumes it.
    launch.attach(&mut child, 512 * 1024 * 1024).unwrap();
    child.retain_until_exit(frames.clone());
    if let Some(mut stderr) = child.take_stderr() {
        std::thread::spawn(move || std::io::copy(&mut stderr, &mut std::io::sink()));
    }
    let mut stdin = child.take_stdin().unwrap();
    let mut stdout = child.take_stdout().unwrap();
    let (events, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(Some(packet)) = protocol::read::<Event>(&mut stdout) {
            if events
                .send(identity.receive_event(packet).unwrap())
                .is_err()
            {
                break;
            }
        }
    });
    protocol::write(
        &mut stdin,
        &Request::Init {
            identity: Some(Box::new(identity)),
            version: protocol::VERSION,
            url: url.clone(),
            offline: false,
            blocked_hosts: String::new(),
            allowed_hosts: String::new(),
            storage_dir: None,
            broker_address: None,
            broker_token: Some(token),
            broker_fds: descriptors,
            frame_path: None,
            frame_fd: Some(frame_fd),
        },
    )
    .unwrap();
    let mut worker = Worker {
        session,
        identity,
        stdin,
        events: receiver,
        revision: protocol::DocumentRevision(0),
        _child: child,
        _profile: profile,
    };
    let Event::DocumentCommitted { revision, .. } =
        worker.wait(&|event| matches!(event, Event::DocumentCommitted { .. }))
    else {
        unreachable!()
    };
    worker.revision = revision;
    worker.session.take_committed_principal(Some(&url));
    worker.wait(&|event| matches!(event, Event::State { loading: false, .. }));
    worker
}

/// Loads a page on `source`, submits its form and approves it as the browser does, then
/// sends it again when `resubmit`. Returns whether the worker called the answer a form document.
fn submit(source: &str, target: &str, shown: &str, resubmit: bool) -> bool {
    let mut worker = open(source);
    let (address, form) = worker.submit();
    assert_eq!(address, target);
    worker.session.begin_navigation(&address.parse().unwrap());
    protocol::write(
        &mut worker.stdin,
        &worker.identity.command(Request::LoadForm {
            url: address.clone(),
            serial: 1,
            form,
            resubmit: false,
        }),
    )
    .unwrap();
    let announced = std::cell::Cell::new(false);
    let revision = std::cell::Cell::new(None);
    let settle = |expected: u64, worker: &mut Worker| {
        announced.set(false);
        let state = worker.wait(&|event| {
            if let Event::Content {
                event: ContentEvent::FormDocument { form: id, .. },
                ..
            } = event
            {
                assert_eq!(*id, form);
                announced.set(true);
            }
            if let Event::DocumentCommitted {
                revision: current, ..
            } = event
            {
                revision.set(Some(*current));
            }
            matches!(event, Event::State { serial, loading: false, title, .. } if *serial == expected && !title.is_empty())
        });
        assert!(
            matches!(&state, Event::State { title, url, .. } if title == "saved" && url == shown),
            "{state:?}"
        );
        // The announcement may follow the state; an evaluation marks the end of the batch.
        let context = protocol::RequestContext {
            document: protocol::DocumentId(expected),
            revision: revision.get().unwrap(),
            request: protocol::RequestId(10 + expected),
        };
        protocol::write(
            &mut worker.stdin,
            &worker.identity.command(Request::EvaluateDocument {
                context,
                source: "1".into(),
            }),
        )
        .unwrap();
        worker.wait(&|event| {
            if matches!(
                event,
                Event::Content {
                    event: ContentEvent::FormDocument { .. },
                    ..
                }
            ) {
                announced.set(true);
            }
            matches!(event, Event::DocumentEvaluated { context: done, .. } if *done == context)
        });
    };
    settle(1, &mut worker);
    let first = announced.get();
    if resubmit {
        worker.session.take_committed_principal(Some(target));
        worker.session.begin_resubmission(&address.parse().unwrap());
        protocol::write(
            &mut worker.stdin,
            &worker.identity.command(Request::LoadForm {
                url: address,
                serial: 2,
                form,
                resubmit: true,
            }),
        )
        .unwrap();
        settle(2, &mut worker);
        assert!(announced.get(), "the answer can be sent again repeatedly");
    }
    worker.close();
    first
}

fn form(action: &str) -> String {
    format!(
        "<title>form</title><form method=post action='{action}'><input name=choice value=accept></form>"
    )
}
fn header(request: &str, name: &str) -> Option<String> {
    request
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim().to_owned())
}

#[test]
fn a_post_form_loads_once_the_browser_approves_it() {
    let (origin, requests) = serve(form("/save"));
    let target = format!("{origin}/save");
    assert!(submit(&origin, &target, &target, false));
    let post = requests
        .iter()
        .find(|request| request.starts_with("POST "))
        .unwrap();
    assert!(post.starts_with("POST /save "), "{post}");
    assert!(post.ends_with("choice=accept"), "{post}");
    assert_eq!(header(&post, "origin"), Some(origin));
}

#[test]
fn a_cross_origin_post_form_names_the_submitting_origin() {
    let (target, requests) = serve(String::new());
    let (source, _pages) = serve(form(&format!("{target}/save")));
    let target = format!("{target}/save");
    assert!(submit(&source, &target, &target, true));
    // Sending it again repeats the body and still names the page that first sent it.
    let posts: Vec<_> = requests
        .try_iter()
        .filter(|request| request.starts_with("POST "))
        .collect();
    assert_eq!(posts.len(), 2);
    for post in posts {
        assert_eq!(header(&post, "origin"), Some(source.clone()), "{post}");
        assert!(post.ends_with("choice=accept"), "{post}");
    }
}

#[test]
fn a_redirect_after_post_reloads_as_an_ordinary_page() {
    let (origin, _requests) = serve(form("/redirect"));
    assert!(!submit(
        &origin,
        &format!("{origin}/redirect"),
        &format!("{origin}/done"),
        false
    ));
}

#[test]
fn a_get_form_asks_the_browser_to_load_its_address() {
    let (origin, _requests) = serve(
        "<title>search</title><form action=/search><input name=q value='two words'></form>".into(),
    );
    let mut worker = open(&origin);
    // Marked as a form, so the browser does not ask about the edits it carries.
    assert_eq!(worker.submit(), (format!("{origin}/search?q=two+words"), 0));
    worker.close();
}

#[test]
fn the_first_iframe_of_a_page_loads_through_the_broker() {
    let (origin, requests) = serve("<title>embedder</title><iframe src=/framed></iframe>".into());
    let worker = open(&origin);
    // The broker reserves id 1 for the page itself and refuses a frame that claims it.
    let seen = std::iter::from_fn(|| requests.recv_timeout(Duration::from_secs(5)).ok())
        .find(|request| request.starts_with("GET /from-the-frame.js "));
    assert!(seen.is_some(), "the frame's own document must load and run");
    worker.close();
}

#[test]
fn a_cross_origin_iframe_makes_requests_as_itself() {
    let (framed, requests) = serve(
        "<script src=/from-the-frame.js></script><script>fetch('/fetched', {method: 'POST'})</script>"
            .into(),
    );
    let (origin, _pages) = serve(format!(
        "<title>embedder</title><iframe src='{framed}/'></iframe><iframe sandbox=allow-scripts src='{framed}/'></iframe>"
    ));
    let worker = open(&origin);
    let mut seen = Vec::new();
    while seen.len() < 6
        && let Ok(request) = requests.recv_timeout(Duration::from_secs(5))
    {
        seen.push(request);
    }
    let count = |start: &str| seen.iter().filter(|r| r.starts_with(start)).count();
    // Each document is fetched once: a frame's address is not also tried as an image.
    assert_eq!(count("GET / "), 2, "{seen:#?}");
    assert_eq!(count("GET /from-the-frame.js "), 2, "{seen:#?}");
    let mut origins: Vec<_> = seen
        .iter()
        .filter(|r| r.starts_with("POST /fetched "))
        .filter_map(|r| header(r, "origin"))
        .collect();
    origins.sort();
    // The sandboxed frame has an opaque origin.
    assert_eq!(origins, [framed, "null".into()], "{seen:#?}");
    worker.close();
}
