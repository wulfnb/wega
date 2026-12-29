//! One private worker per Wega tab. No window, network control port or Servo VM.
use protocol::{
    Command, ContentEvent, DialogId, DocumentContext, DocumentId, DocumentRevision, ErrorCode,
    Event, ProtocolError,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::Write,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use wega_engine::{Engine, Limits, NetworkPolicy, PageEvent, Pointer, PointerKind, Url};
use wega_protocol as protocol;
enum Work {
    Command(Command),
    Rejected(protocol::RequestContext, ProtocolError),
    Wake,
    Invalid(String),
}

fn document_context(view: &wega_engine::View, serial: u64, version: u32) -> DocumentContext {
    DocumentContext {
        document: DocumentId(if version >= 9 {
            view.document_generation()
        } else {
            serial
        }),
        revision: DocumentRevision(view.document_revision()),
    }
}

struct RunningRequest {
    queue: Arc<Mutex<protocol::queue::CommandQueue>>,
    context: protocol::RequestContext,
}

impl Drop for RunningRequest {
    fn drop(&mut self) {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .finish(self.context);
    }
}

fn main() {
    // Keep enough native stack headroom on Windows for the bounded V8 host.
    let result = wega_platform::launch::validate_worker_start(std::env::args().skip(1))
        .map_err(|error| error.to_string())
        .and_then(|_| {
            eprintln!("Wega content startup: native entry policy verified");
            std::thread::Builder::new()
                .name("wega-dom".into())
                .stack_size(wega_engine::ENGINE_THREAD_STACK)
                .spawn(|| run().map_err(|error| error.to_string()))
                .map_err(|error| error.to_string())
                .and_then(|thread| {
                    thread
                        .join()
                        .unwrap_or_else(|_| Err("DOM worker thread panicked".into()))
                })
        });
    if let Err(error) = result {
        eprintln!("Wega engine worker: {error}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--lite") {
        wega_adapter_v8::set_lite_mode();
    }
    let (sender, receiver) = mpsc::sync_channel(32);
    let queue: Arc<Mutex<protocol::queue::CommandQueue>> = Default::default();
    let input_queue = queue.clone();
    let reader = sender.clone();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut initialized = false;
        let mut identity = None;
        loop {
            match protocol::read::<Command>(&mut stdin) {
                Ok(Some(packet)) => {
                    let command = if !initialized {
                        match &packet {
                            Command::Init {
                                version,
                                identity: offered,
                                ..
                            } if protocol::supports_version(*version) => {
                                initialized = true;
                                if *version >= 11 {
                                    match offered
                                        .as_deref()
                                        .copied()
                                        .filter(|value| value.validate().is_ok())
                                    {
                                        Some(value) => identity = Some(value),
                                        None => {
                                            let _ = reader.send(Work::Invalid(
                                                "Missing or invalid session identity".into(),
                                            ));
                                            break;
                                        }
                                    }
                                }
                                packet
                            }
                            _ => {
                                let _ = reader.send(Work::Invalid("Expected Init".into()));
                                break;
                            }
                        }
                    } else if let Some(identity) = identity {
                        match identity.receive_command(packet) {
                            Ok(command) => command,
                            Err(error) => {
                                let _ = reader.send(Work::Invalid(error.message));
                                break;
                            }
                        }
                    } else {
                        packet
                    };
                    if identity.is_some()
                        && matches!(&command, Command::Evaluate(_) | Command::CheckPageState(_))
                    {
                        let _ = reader.send(Work::Invalid(
                            "Unscoped document operation in session protocol".into(),
                        ));
                        break;
                    }
                    if let Command::CancelRequest(context) = command {
                        input_queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .cancel(context);
                        continue;
                    }
                    if let Some(context) = protocol::scoped_context(&command) {
                        let timeout = if matches!(&command, Command::CheckDocumentState(_)) {
                            protocol::PAGE_STATE_TIMEOUT_MS
                        } else if matches!(
                            &command,
                            Command::CaptureDocument { .. } | Command::NavigateDocument { .. }
                        ) {
                            protocol::HARNESS_TIMEOUT_MS
                        } else if let Command::Inspector { request, .. } = &command {
                            request
                                .command_hint()
                                .map_or(protocol::inspector::INSPECTOR_TIMEOUT_MS, |c| {
                                    c.timeout_ms()
                                })
                        } else {
                            protocol::EVALUATION_TIMEOUT_MS
                        };
                        let mut queue = input_queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let admitted = if identity.is_some() {
                            queue.admit_once(
                                context,
                                Instant::now(),
                                Duration::from_millis(timeout),
                            )
                        } else {
                            queue.admit(context, Instant::now(), Duration::from_millis(timeout))
                        };
                        drop(queue);
                        if let Err(error) = admitted {
                            if reader.send(Work::Rejected(context, error)).is_err() {
                                break;
                            }
                            continue;
                        }
                    }
                    if reader.send(Work::Command(command)).is_err() {
                        break;
                    }
                }
                Ok(None) => {
                    let _ = reader.send(Work::Command(Command::Shutdown));
                    break;
                }
                Err(error) => {
                    let _ = reader.send(Work::Invalid(error.to_string()));
                    break;
                }
            }
        }
    });
    let (
        version,
        identity,
        url,
        policy,
        storage_dir,
        broker_address,
        broker_token,
        broker_fds,
        frame_path,
        frame_fd,
    ) = match receiver.recv()? {
        Work::Command(Command::Init {
            version,
            identity,
            url,
            offline,
            blocked_hosts,
            allowed_hosts,
            storage_dir,
            broker_address,
            broker_token,
            broker_fds,
            frame_path,
            frame_fd,
            // Legacy v4/v5 packets retain their shape. Scoped v6 operations
            // are only sent in response to the corresponding new commands.
        }) if protocol::supports_version(version) => (
            version,
            identity.map(|identity| *identity),
            Url::parse(&url)?,
            NetworkPolicy {
                offline,
                blocked_hosts,
                allowed_hosts,
                allow_loopback: true,
                ..Default::default()
            },
            storage_dir,
            broker_address,
            broker_token,
            broker_fds,
            frame_path,
            frame_fd,
        ),
        _ => return Err("Expected versioned Init as the first private command".into()),
    };
    let required =
        std::env::args().any(|argument| argument == wega_platform::sandbox::REQUIRED_ARGUMENT);
    if required
        && (version < 14
            || storage_dir.is_some()
            || broker_address.is_some()
            || broker_fds.len() != 4
            || frame_path.is_some()
            || frame_fd.is_none()
            || identity.and_then(|identity| identity.service).is_none())
    {
        return Err(
            "Required worker received an ambient path or incomplete resource grants".into(),
        );
    }
    let has_endpoint = broker_address.is_some() || !broker_fds.is_empty();
    if (version < 13 && frame_fd.is_some()) || (frame_fd.is_some() && frame_path.is_some()) {
        return Err("Invalid frame grant negotiation".into());
    }
    let frame_store = if let Some(descriptor) = frame_fd {
        #[cfg(any(unix, windows))]
        {
            Some(wega_platform::FrameStore::from_file(
                wega_platform::inherited::duplicate_file(descriptor)?,
                protocol::MAX_PIXELS * 4,
            )?)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = descriptor;
            return Err("Inherited frame descriptors are unavailable on this platform".into());
        }
    } else if let Some(path) = frame_path {
        Some(wega_platform::FrameStore::open(
            std::path::Path::new(&path),
            protocol::MAX_PIXELS * 4,
        )?)
    } else {
        None
    };
    if (version < 13 && !broker_fds.is_empty())
        || (broker_address.is_some() && !broker_fds.is_empty())
        || (version >= 11
            && (has_endpoint != broker_token.is_some()
                || has_endpoint != identity.and_then(|value| value.service).is_some()))
    {
        return Err("Incomplete or inconsistent broker service binding".into());
    }
    let wake = sender.clone();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = wake.try_send(Work::Wake);
    });
    #[cfg(any(unix, windows))]
    let inherited = if broker_fds.is_empty() {
        None
    } else {
        Some(wega_platform::inherited::duplicate_channels(&broker_fds)?)
    };
    #[cfg(not(any(unix, windows)))]
    if !broker_fds.is_empty() {
        return Err("Inherited Unix broker channels are unavailable on this platform".into());
    }
    if required {
        wega_platform::sandbox::finish_grants()?;
    }
    eprintln!("Wega content startup: resource grants accepted");
    let mut engine = if let Some(token) = broker_token {
        #[cfg(any(unix, windows))]
        let remote = if let Some(channels) = inherited {
            wega_network::Remote::inherited(
                channels,
                token,
                identity
                    .and_then(|value| value.service)
                    .ok_or("Missing broker service identity")?,
            )?
        } else {
            let address = broker_address.ok_or("Missing broker endpoint")?;
            if version >= 11 {
                wega_network::Remote::bound(
                    &address,
                    token,
                    identity
                        .and_then(|value| value.service)
                        .ok_or("Missing broker service identity")?,
                )?
            } else {
                wega_network::Remote::new(&address, token)?
            }
        };
        #[cfg(not(any(unix, windows)))]
        let remote = if version >= 11 {
            let address = broker_address.ok_or("Missing broker endpoint")?;
            wega_network::Remote::bound(
                &address,
                token,
                identity
                    .and_then(|value| value.service)
                    .ok_or("Missing broker service identity")?,
            )?
        } else {
            let address = broker_address.ok_or("Missing broker endpoint")?;
            wega_network::Remote::new(&address, token)?
        };
        Engine::with_broker(Limits::default(), policy, wake, remote)?
    } else {
        Engine::new(Limits::default(), policy, wake)?
    };
    if let Some(path) = storage_dir {
        engine = engine.with_storage_dir(path.into());
    }
    eprintln!("Wega content startup: engine initialized");
    let mut view = engine.create_view(url)?;
    view.browser_forms = version >= 27;
    view.separate_script_errors = version >= 12;
    eprintln!("Wega content startup: document realm initialized");
    let shared = frame_store.is_some();
    if let Some(store) = frame_store {
        view.configure_shared_store(store)?;
    }
    let mut credits = [None, None];
    let mut sequence = 0_u64;
    let mut pending_target = None;
    let mut pending_revision = None;
    let mut serial = 0_u64;
    let mut frozen = false;
    let interval = std::time::Duration::from_secs(2);
    let mut sampled = std::time::Instant::now() - interval;
    let mut rss_bytes = wega_platform::resident_bytes();
    let mut metrics = (0, 0);
    // Present only for session-protocol workers that can be addressed by a TargetId.
    let mut inspector = identity.map(|identity| {
        wega_engine::inspector::Backend::new(protocol::inspector::TargetId::of(&identity), version)
    });
    let mut frame_inspectors: std::collections::BTreeMap<
        protocol::identity::FrameId,
        wega_engine::inspector::Backend,
    > = std::collections::BTreeMap::new();
    let output = Rc::new(RefCell::new(std::io::stdout().lock()));
    let event_output = output.clone();
    let write = move |event: &Event| {
        protocol::identity::write_event(&mut *event_output.borrow_mut(), event, version, identity)
    };
    let receiver = Rc::new(receiver);
    // Commands that arrive while a dialog waits for its answer run afterwards.
    let deferred: Rc<RefCell<VecDeque<Work>>> = Default::default();
    {
        let write = write.clone();
        let receiver = receiver.clone();
        let deferred = deferred.clone();
        let admission = queue.clone();
        let mut next_dialog = 0_u64;
        view.set_document_dialog_handler(Box::new(
            move |generation, revision, document_url, kind, message, default| {
                next_dialog = next_dialog.checked_add(1)?;
                let id = DialogId(next_dialog);
                let context = DocumentContext {
                    document: DocumentId(generation),
                    revision: DocumentRevision(revision),
                };
                // Parsing may reach an inline alert before poll() returns to the host loop.
                if version >= 9
                    && write(&Event::DocumentCommitted {
                        serial: generation,
                        revision: context.revision,
                        url: (version >= 11).then(|| document_url.to_string()),
                    })
                    .is_err()
                {
                    return None;
                }
                let event = protocol::content_event(
                    version,
                    context,
                    ContentEvent::Dialog {
                        id,
                        kind: kind.into(),
                        message: message.into(),
                        default: default.into(),
                    },
                );
                if write(&event).is_err() {
                    return None;
                }
                let deadline = Instant::now() + Duration::from_secs(300);
                let answer = (|| {
                    loop {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        match receiver.recv_timeout(remaining) {
                            Ok(Work::Command(Command::AnswerDialog {
                                context: answered,
                                id: answered_id,
                                value,
                            })) if version >= 9 && answered == context && answered_id == id => {
                                return value;
                            }
                            Ok(Work::Command(Command::AnswerDialog { .. })) => {}
                            Ok(Work::Command(Command::DialogReply(value))) if version < 9 => {
                                return value;
                            }
                            Ok(Work::Command(Command::DialogReply(_))) => {}
                            Ok(Work::Wake) => {}
                            Ok(work @ Work::Invalid(_)) => {
                                deferred.borrow_mut().push_back(work);
                                return None;
                            }
                            Ok(work @ Work::Command(Command::Shutdown)) => {
                                deferred.borrow_mut().push_back(work);
                                return None;
                            }
                            Ok(
                                work @ Work::Command(
                                    Command::Load { .. } | Command::LoadForm { .. } | Command::Stop,
                                ),
                            ) => {
                                deferred.borrow_mut().push_back(work);
                                return None;
                            }
                            Ok(work) => {
                                let mut queue = deferred.borrow_mut();
                                if queue.len() < 64 {
                                    queue.push_back(work);
                                } else {
                                    let rejection = match work {
                                        Work::Command(command) => {
                                            protocol::scoped_context(&command).map(|context| {
                                                admission
                                                    .lock()
                                                    .unwrap_or_else(
                                                        std::sync::PoisonError::into_inner,
                                                    )
                                                    .finish(context);
                                                Event::RequestFailed {
                                                    context,
                                                    error: ProtocolError::new(
                                                        ErrorCode::ResourceLimit,
                                                        "Dialog command queue is full",
                                                    ),
                                                }
                                            })
                                        }
                                        Work::Rejected(context, error) => {
                                            Some(Event::RequestFailed { context, error })
                                        }
                                        Work::Wake | Work::Invalid(_) => None,
                                    };
                                    if let Some(event) = rejection
                                        && write(&event).is_err()
                                    {
                                        return None;
                                    }
                                }
                            }
                            Err(_) => return None,
                        }
                    }
                })();
                if version >= 9 {
                    let _ = write(&protocol::content_event(
                        version,
                        context,
                        ContentEvent::DialogClosed(id),
                    ));
                }
                answer
            },
        ));
    }
    let mut activation = None;
    let mut reported_commit = None;
    let mut report_commit = |view: &wega_engine::View, serial| -> std::io::Result<()> {
        let context = document_context(view, serial, version);
        let serial = context.document.0;
        let revision = context.revision;
        if (version < 9 || revision.0 > 0) && reported_commit != Some((serial, revision)) {
            if version >= 7 {
                write(&Event::DocumentCommitted {
                    serial,
                    revision,
                    url: (version >= 11).then(|| view.url.to_string()),
                })?;
            }
            reported_commit = Some((serial, revision));
        }
        Ok(())
    };
    write(&Event::Ready { version })?;
    let mut viewport = (1000, 700, 1.0, 1.0, false);
    let config = |(width_px, height_px, scale, zoom, dark)| wega_engine::ViewportConfig {
        width_px,
        height_px,
        scale,
        zoom,
        dark,
    };
    view.set_viewport(config(viewport));
    let mut state = String::new();
    let frame_interval = std::time::Duration::from_millis(33);
    let mut last_frame = std::time::Instant::now() - std::time::Duration::from_secs(1);
    loop {
        report_commit(&view, serial)?;
        if sampled.elapsed() >= interval {
            rss_bytes = wega_platform::resident_bytes();
            metrics = (view.node_count(), view.heap_bytes());
            sampled = std::time::Instant::now();
        }
        if let Some(result) = view.take_painted() {
            let completed_target = pending_target.take();
            let completed_revision = pending_revision.take().unwrap_or(DocumentRevision(0));
            match result {
                Ok(frame) => {
                    if frame.serial == serial
                        && completed_revision.0 == view.document_revision()
                        && !frozen
                    {
                        match frame.pixels {
                            wega_engine::Pixels::Shared { slot, sequence } => {
                                write(&Event::SharedFrame {
                                    serial: frame.serial,
                                    revision: completed_revision,
                                    width: frame.width,
                                    height: frame.height,
                                    slot,
                                    sequence,
                                })?
                            }
                            wega_engine::Pixels::Owned(bytes) => {
                                write(&Event::Frame {
                                    serial: frame.serial,
                                    revision: completed_revision,
                                    width: frame.width,
                                    height: frame.height,
                                })?;
                                let mut output = output.borrow_mut();
                                output.write_all(&bytes)?;
                                output.flush()?;
                            }
                        }
                    } else if let wega_engine::Pixels::Shared { slot, sequence } = frame.pixels
                        && credits[slot as usize] == Some(sequence)
                    {
                        credits[slot as usize] = None;
                    }
                }
                Err(error) => {
                    if let Some((slot, _)) = completed_target {
                        credits[slot as usize] = None;
                    }
                    if completed_revision.0 == view.document_revision() {
                        write(&protocol::content_event(
                            version,
                            document_context(&view, serial, version),
                            ContentEvent::Compatibility(error),
                        ))?;
                    }
                }
            }
        }
        view.poll();
        report_commit(&view, serial)?;
        if version >= 22
            && let Some(backend) = &mut inspector
        {
            // One branch when no session is subscribed; never queues anything.
            let context = document_context(&view, serial, version);
            for (session, seq, event) in backend.observe(context, view.loading, &view) {
                write(&Event::InspectorEvent {
                    context,
                    session,
                    seq,
                    event,
                })?;
            }
        }
        if version >= 22 {
            for (frame_id, frame_backend) in &mut frame_inspectors {
                if let Some(target) = view.frame_target(frame_id.0) {
                    for (session, seq, event) in
                        frame_backend.observe(target.context, target.loading, target.port)
                    {
                        write(&Event::InspectorEvent {
                            context: target.context,
                            session,
                            seq,
                            event,
                        })?;
                    }
                }
            }
        }
        if let Some(reason) = view.take_script_failure() {
            write(&protocol::content_event(
                version,
                document_context(&view, serial, version),
                ContentEvent::ScriptStopped(reason.chars().take(4096).collect()),
            ))?;
            return Err(format!("Script execution stopped: {reason}").into());
        }
        let snapshot = Event::State {
            serial,
            rss_bytes,
            url: view.url.to_string(),
            title: view.title(),
            loading: view.loading,
            nodes: metrics.0,
            js_heap: metrics.1,
            back: view.document_history().0,
            forward: view.document_history().1,
        };
        let serialized = serde_json::to_string(&snapshot)?;
        if state != serialized {
            write(&snapshot)?;
            state = serialized;
        }
        let diagnostic = |context, level, message: &str| Event::Diagnostic {
            context: Some(context),
            record: protocol::DiagnosticRecord {
                level,
                message: message.chars().take(4096).collect(),
                source: None,
                line: None,
                col: None,
            },
        };
        while let Some(error) = view.script_errors.pop_front() {
            let context = document_context(&view, serial, version);
            write(&diagnostic(
                context,
                protocol::DiagnosticLevel::Error,
                &error,
            ))?;
        }
        while let Some(notice) = view.notices.pop_front() {
            let doc_context = document_context(&view, serial, version);
            if version >= 12 {
                write(&diagnostic(
                    doc_context,
                    protocol::DiagnosticLevel::Info,
                    &notice,
                ))?;
            }
            write(&protocol::content_event(
                version,
                doc_context,
                ContentEvent::Notice(notice.chars().take(4096).collect()),
            ))?;
        }
        if let Some(reason) = view.compatibility.take() {
            write(&protocol::content_event(
                version,
                document_context(&view, serial, version),
                ContentEvent::Compatibility(reason.chars().take(4096).collect()),
            ))?;
        }
        while let Some(url) = view.next_navigation() {
            write(&protocol::content_event(
                version,
                document_context(&view, serial, version),
                ContentEvent::Navigate(url.to_string()),
            ))?;
        }
        while let Some(event) = view.events.pop_front() {
            match event {
                PageEvent::FormDocument { url, form } => {
                    write(&protocol::content_event(
                        version,
                        document_context(&view, serial, version),
                        ContentEvent::FormDocument {
                            url: url.to_string(),
                            form,
                        },
                    ))?;
                }
                PageEvent::SubmitForm { url, form } => {
                    write(&protocol::content_event(
                        version,
                        document_context(&view, serial, version),
                        ContentEvent::SubmitForm {
                            url: url.to_string(),
                            form,
                        },
                    ))?;
                }
                PageEvent::FrameAttached {
                    parent,
                    frame,
                    url,
                    name,
                    sandbox,
                } => {
                    write(&Event::FrameAttached {
                        parent,
                        frame,
                        url,
                        name,
                        sandbox,
                    })?;
                }
                PageEvent::FrameDetached { frame } => {
                    frame_inspectors.remove(&frame);
                    write(&Event::FrameDetached { frame })?;
                }
                PageEvent::FrameNavigated { frame, url, origin } => {
                    frame_inspectors.remove(&frame);
                    write(&Event::FrameNavigated { frame, url, origin })?;
                }
                PageEvent::FramePostMessage {
                    source,
                    target,
                    origin,
                    target_origin,
                    message,
                } => {
                    write(&Event::FramePostMessage {
                        source,
                        target,
                        origin,
                        target_origin,
                        message,
                    })?;
                }
                other => {
                    let content_ev = match other {
                        PageEvent::Download(url) => ContentEvent::Download {
                            cookies: view.download_cookies(&url),
                            url: url.to_string(),
                        },
                        PageEvent::OpenWindow(url) => {
                            if version >= 11 {
                                let context = document_context(&view, serial, version);
                                let Some((owner, token)) = activation.take() else {
                                    continue;
                                };
                                if owner != context {
                                    continue;
                                }
                                ContentEvent::ActivatedOpenWindow {
                                    url: url.to_string(),
                                    activation: token,
                                }
                            } else {
                                ContentEvent::OpenWindow(url.to_string())
                            }
                        }
                        PageEvent::Traverse(delta) => ContentEvent::TraverseUnhandled(delta),
                        PageEvent::Cursor(cursor) => ContentEvent::Cursor(cursor),
                        PageEvent::Favicon(url) => ContentEvent::Favicon(url.to_string()),
                        PageEvent::Status(status) => ContentEvent::Status(status),
                        PageEvent::Authentication { url, realm } => {
                            ContentEvent::Authentication { url, realm }
                        }
                        PageEvent::Accessibility(json) => ContentEvent::Accessibility(json),
                        PageEvent::FileDialog {
                            id,
                            multiple,
                            accept,
                        } => ContentEvent::FileDialog {
                            id,
                            multiple,
                            accept,
                        },
                        PageEvent::ClipboardWrite(text) => ContentEvent::ClipboardWrite(text),
                        PageEvent::FindResult {
                            active_match_ordinal,
                            number_of_matches,
                            query,
                        } => ContentEvent::FindResult {
                            active_match_ordinal,
                            number_of_matches,
                            query,
                        },
                        PageEvent::PermissionPrompt {
                            id,
                            origin,
                            feature,
                        } => {
                            let session = protocol::identity::SessionIdentity {
                                tab: protocol::identity::TabId(1),
                                frame: protocol::identity::FrameId(1),
                                process: protocol::identity::ProcessSessionId([1; 16]),
                                service: None,
                            };
                            ContentEvent::PermissionPrompt(
                                wega_protocol::permissions::PermissionPromptRequest {
                                    id,
                                    session,
                                    document: document_context(&view, serial, version),
                                    origin: wega_protocol::authority::Origin::Tuple(origin),
                                    feature,
                                },
                            )
                        }
                        PageEvent::PermissionRevoked { origin, feature } => {
                            ContentEvent::PermissionRevoked { origin, feature }
                        }
                        PageEvent::NotificationShow { id, title, options } => {
                            ContentEvent::NotificationShow { id, title, options }
                        }
                        PageEvent::NotificationClose { id } => {
                            ContentEvent::NotificationClose { id }
                        }
                        PageEvent::Fullscreen(enabled) => ContentEvent::Fullscreen(enabled),
                        PageEvent::ProtocolRegister(reg) => ContentEvent::ProtocolRegister(reg),
                        PageEvent::ExternalApp(url) => ContentEvent::ExternalApp(url),
                        _ => unreachable!(),
                    };
                    write(&protocol::content_event(
                        version,
                        document_context(&view, serial, version),
                        content_ev,
                    ))?;
                }
            }
        }
        let slot = credits.iter().position(Option::is_none);
        let can_paint = !view.paint_pending() && (!shared || slot.is_some());
        if view.needs_paint() && can_paint && last_frame.elapsed() >= frame_interval {
            let target = if shared {
                let slot = slot.unwrap();
                sequence = sequence.checked_add(1).ok_or("Frame identity exhausted")?;
                credits[slot] = Some(sequence);
                wega_engine::FrameTarget::Shared {
                    slot: slot as u8,
                    sequence,
                }
            } else {
                wega_engine::FrameTarget::Owned
            };
            match view.begin_paint(config(viewport), serial, target) {
                Ok(()) => {
                    pending_target = match target {
                        wega_engine::FrameTarget::Shared { slot, sequence } => {
                            Some((slot, sequence))
                        }
                        wega_engine::FrameTarget::Owned => None,
                    };
                    pending_revision = Some(DocumentRevision(view.document_revision()));
                    last_frame = std::time::Instant::now();
                }
                Err(error) => {
                    if let wega_engine::FrameTarget::Shared { slot, .. } = target {
                        credits[slot as usize] = None;
                    }
                    frozen = true;
                    view.freeze(true);
                    write(&protocol::content_event(
                        version,
                        document_context(&view, serial, version),
                        ContentEvent::Compatibility(error),
                    ))?;
                }
            }
        }
        let mut delay = view.next_wakeup();
        if view.needs_paint() && can_paint {
            let frame_delay = frame_interval.saturating_sub(last_frame.elapsed());
            delay = Some(delay.map_or(frame_delay, |d| d.min(frame_delay)));
        }
        let resource_delay = interval.saturating_sub(sampled.elapsed());
        delay = Some(delay.map_or(resource_delay, |delay| delay.min(resource_delay)));
        // A console backlog is drained in small batches between other work, not by sleeping
        // until something unrelated wakes the loop.
        if version >= 23
            && inspector
                .as_ref()
                .is_some_and(|backend| backend.has_backlog(&view))
        {
            let pace = Duration::from_millis(2);
            delay = Some(delay.map_or(pace, |delay| delay.min(pace)));
        }
        let queued = deferred.borrow_mut().pop_front();
        let work = if let Some(work) = queued {
            work
        } else if let Some(delay) = delay {
            match receiver.recv_timeout(delay) {
                Ok(work) => work,
                Err(mpsc::RecvTimeoutError::Timeout) => Work::Wake,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match receiver.recv() {
                Ok(work) => work,
                Err(_) => break,
            }
        };
        let context = match &work {
            Work::Command(command) => protocol::scoped_context(command),
            _ => None,
        };
        let _running = if let Some(context) = context {
            let started = queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .start(context, Instant::now());
            if let Err(error) = started {
                write(&Event::RequestFailed { context, error })?;
                continue;
            }
            Some(RunningRequest {
                queue: queue.clone(),
                context,
            })
        } else {
            None
        };
        match work {
            Work::Invalid(error) => return Err(error.into()),
            Work::Wake => {}
            Work::Rejected(context, error) => write(&Event::RequestFailed { context, error })?,
            Work::Command(command) => {
                match command {
                    Command::Activate {
                        context,
                        activation: token,
                    } => {
                        if context == document_context(&view, serial, version) {
                            activation = Some((context, token));
                        }
                    }
                    Command::Session { .. } => return Err("Nested session command".into()),
                    Command::CancelRequest(_) => {} // Consumed by the input thread.
                    Command::AnswerDialog { .. } => {} // A late answer has no authority over another prompt.
                    Command::Capabilities => {
                        write(&Event::Capabilities {
                            version,
                            supported: protocol::capabilities(version)
                                .into_iter()
                                .filter(|capability| {
                                    cfg!(any(unix, windows))
                                        || !matches!(
                                            capability,
                                            protocol::Capability::InheritedBroker
                                                | protocol::Capability::InheritedFrames
                                        )
                                })
                                .collect(),
                        })?;
                    }
                    Command::EvaluateDocument { context, source } => {
                        if context.document != DocumentId(serial)
                            || (version >= 7 && context.revision.0 != view.document_revision())
                        {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::StaleDocument,
                                    "Document navigated before evaluation",
                                ),
                            })?;
                            continue;
                        }
                        // Navigation can retain the old DOM until the replacement commits.
                        // Never execute a new-generation request against that retained DOM.
                        if view.loading {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::InvalidRequest,
                                    "Document has not finished loading",
                                ),
                            })?;
                            continue;
                        }
                        let result = match view.evaluate_json(&source) {
                            Ok(value) if value.len() <= protocol::MAX_RESULT_BYTES => Ok(value),
                            Ok(_) => Err(ProtocolError::new(
                                ErrorCode::ResourceLimit,
                                "Evaluation result exceeds the IPC budget",
                            )),
                            Err(error) if error == "Evaluation result exceeds the IPC budget" => {
                                Err(ProtocolError::new(ErrorCode::ResourceLimit, error))
                            }
                            Err(error) => {
                                Err(ProtocolError::new(ErrorCode::ScriptException, error))
                            }
                        };
                        write(&Event::DocumentEvaluated { context, result })?;
                    }
                    Command::Inspector { context, request } => {
                        if context.document != DocumentId(serial)
                            || context.revision.0 != view.document_revision()
                        {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::StaleDocument,
                                    "Document navigated before the inspector request",
                                ),
                            })?;
                            continue;
                        }
                        let Some(backend) = inspector.as_mut().filter(|_| version >= 22) else {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::Unsupported,
                                    "Inspector is not offered by this session",
                                ),
                            })?;
                            continue;
                        };
                        match request.decode().and_then(|decoded| {
                        if decoded.command.needs_style_version() && version < 25 {
                            Err(protocol::inspector::InspectorError::new(
                                protocol::inspector::InspectorErrorCode::UnsupportedVersion,
                                "Styles need protocol 25",
                            ))
                        } else if decoded.command.needs_dom_version() && version < 24 {
                            Err(protocol::inspector::InspectorError::new(
                                protocol::inspector::InspectorErrorCode::UnsupportedVersion,
                                "DOM inspection needs protocol version 24",
                            ))
                        } else if decoded.command.needs_console_version() && version < 23 {
                            Err(protocol::inspector::InspectorError::new(
                                protocol::inspector::InspectorErrorCode::UnsupportedVersion,
                                "Console and evaluation need protocol version 23",
                            ))
                        } else {
                            Ok(decoded)
                        }
                    }) {
                        // The whole payload is unusable, so no session can be named.
                        Err(error) => write(&Event::RequestFailed {
                            context,
                            error: ProtocolError::new(
                                if error.code
                                    == protocol::inspector::InspectorErrorCode::UnsupportedVersion
                                {
                                    ErrorCode::Unsupported
                                } else {
                                    ErrorCode::InvalidRequest
                                },
                                error.message,
                            ),
                        })?,
                        Ok(request) => {
                            let session = request.session;
                            let is_top = identity.as_ref().is_none_or(|id| request.target.frame == id.frame);
                            if is_top {
                                let current = (document_context(&view, serial, version), view.loading);
                                let sampled = wega_engine::inspector::Sampled {
                                    nodes: metrics.0 as u64,
                                    js_heap_bytes: metrics.1 as u64,
                                    viewport: {
                                        let (w, h, scale, zoom, _) = viewport;
                                        let dpr = f64::from(scale) * f64::from(zoom);
                                        (dpr.is_finite() && dpr > 0.0 && w > 0 && h > 0)
                                            .then(|| (f64::from(w) / dpr, f64::from(h) / dpr, dpr))
                                    },
                                };
                                let result = backend.handle(&request, current, sampled, &mut view);
                                write(&Event::InspectorResponse {
                                    context,
                                    session,
                                    result,
                                })?;
                            } else {
                                let frame_key = request.target.frame.0;
                                if let Some(target) = view.frame_target(frame_key) {
                                    let frame_backend = frame_inspectors.entry(request.target.frame).or_insert_with(|| {
                                        wega_engine::inspector::Backend::new(request.target, version)
                                    });
                                    let current = (target.context, target.loading);
                                    let sampled = wega_engine::inspector::Sampled {
                                        nodes: 0,
                                        js_heap_bytes: 0,
                                        viewport: None,
                                    };
                                    let result = frame_backend.handle(&request, current, sampled, target.port);
                                    write(&Event::InspectorResponse {
                                        context,
                                        session,
                                        result,
                                    })?;
                                } else {
                                    write(&Event::InspectorResponse {
                                        context,
                                        session,
                                        result: Err(protocol::inspector::InspectorError::new(
                                            protocol::inspector::InspectorErrorCode::UnknownTarget,
                                            "Frame target not found",
                                        )),
                                    })?;
                                }
                            }
                        }
                    }
                    }
                    Command::InspectorDetach { session } => {
                        if let Some(backend) = &mut inspector {
                            backend.detach(session);
                        }
                        for backend in frame_inspectors.values_mut() {
                            backend.detach(session);
                        }
                    }
                    Command::CheckDocumentState(context) => {
                        if context.document != DocumentId(serial)
                            || (version >= 7 && context.revision.0 != view.document_revision())
                        {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::StaleDocument,
                                    "Document navigated before state check",
                                ),
                            })?;
                            continue;
                        }
                        if view.loading {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::InvalidRequest,
                                    "Document has not finished loading",
                                ),
                            })?;
                            continue;
                        }
                        let dirty =
                            view.evaluate_json("__wega_page_has_edits()").as_deref() != Ok("false");
                        write(&Event::DocumentState { context, dirty })?;
                    }
                    Command::CaptureDocument { context } => {
                        if context.document != DocumentId(serial)
                            || (version >= 7 && context.revision.0 != view.document_revision())
                        {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::StaleDocument,
                                    "Document navigated before capture",
                                ),
                            })?;
                            continue;
                        }
                        if view.loading {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::InvalidRequest,
                                    "Document has not finished loading",
                                ),
                            })?;
                            continue;
                        }
                        if view.paint_pending() {
                            let _ = view.wait_painted();
                            if let Some((slot, sequence)) = pending_target.take()
                                && credits[slot as usize] == Some(sequence)
                            {
                                credits[slot as usize] = None;
                            }
                            let _ = pending_revision.take();
                        }
                        let (width, height) = (800, 600);
                        let result = view.paint(width, height, 1.0, 1.0, false);
                        match result {
                            Ok(frame) => {
                                use sha2::{Digest, Sha256};
                                let mut hasher = Sha256::new();
                                hasher.update(&frame.rgba);
                                let hash = hasher
                                    .finalize()
                                    .iter()
                                    .map(|byte| format!("{byte:02x}"))
                                    .collect::<String>();
                                write(&Event::DocumentCaptured {
                                    context,
                                    width: frame.width,
                                    height: frame.height,
                                    hash,
                                })?;
                            }
                            Err(e) => {
                                write(&Event::RequestFailed {
                                    context,
                                    error: ProtocolError::new(ErrorCode::ResourceLimit, e),
                                })?;
                            }
                        }
                    }
                    Command::NavigateDocument { context, url } => {
                        if context.document != DocumentId(serial)
                            || (version >= 7 && context.revision.0 != view.document_revision())
                        {
                            write(&Event::RequestFailed {
                                context,
                                error: ProtocolError::new(
                                    ErrorCode::StaleDocument,
                                    "Document navigated before navigate command",
                                ),
                            })?;
                            continue;
                        }
                        let parsed = Url::parse(&url);
                        match parsed {
                            Ok(parsed_url) => {
                                serial = serial
                                    .checked_add(1)
                                    .ok_or("Navigation identity exhausted")?;
                                let res = view
                                    .load_for_navigation(parsed_url, serial)
                                    .map_err(|e| ProtocolError::new(ErrorCode::InvalidRequest, e));
                                write(&Event::DocumentNavigated {
                                    context,
                                    status: res,
                                })?;
                            }
                            Err(e) => {
                                write(&Event::DocumentNavigated {
                                    context,
                                    status: Err(ProtocolError::new(
                                        ErrorCode::InvalidRequest,
                                        e.to_string(),
                                    )),
                                })?;
                            }
                        }
                    }
                    Command::FrameNavigate { frame: _, url: _ } => {
                        write(&protocol::content_event(
                            version,
                            DocumentContext {
                                document: DocumentId(serial),
                                revision: protocol::DocumentRevision(view.document_revision()),
                            },
                            ContentEvent::Notice(
                                "Nested browsing contexts are not available in this worker".into(),
                            ),
                        ))?;
                    }
                    Command::FramePostMessage {
                        target,
                        origin,
                        target_origin,
                        message,
                    } => {
                        view.post_frame_message(
                            target,
                            &origin,
                            target_origin.as_deref(),
                            &message,
                        );
                        write(&protocol::content_event(
                            version,
                            DocumentContext {
                                document: DocumentId(serial),
                                revision: protocol::DocumentRevision(view.document_revision()),
                            },
                            ContentEvent::Notice(
                                "Nested browsing contexts are not available in this worker".into(),
                            ),
                        ))?;
                    }
                    Command::Shutdown => break,
                    Command::CheckPageState(request) => {
                        let dirty =
                            view.evaluate_json("__wega_page_has_edits()").as_deref() != Ok("false");
                        write(&Event::PageState { request, dirty })?;
                    }
                    Command::Load {
                        url,
                        serial: requested,
                        bypass_cache,
                    } => {
                        if version >= 11 && serial.checked_add(1) != Some(requested) {
                            return Err("Reused or out-of-order navigation identity".into());
                        }
                        serial = requested;
                        if let Err(error) =
                            Url::parse(&url).map_err(|e| e.to_string()).and_then(|url| {
                                view.load_for_navigation_bypass_cache(url, requested, bypass_cache)
                            })
                        {
                            view.stop_for_navigation(requested);
                            report_commit(&view, serial)?;
                            write(&protocol::content_event(
                                version,
                                document_context(&view, serial, version),
                                ContentEvent::Notice(error),
                            ))?;
                        }
                    }
                    Command::LoadForm {
                        url,
                        serial: requested,
                        form,
                        resubmit: _,
                    } => {
                        if serial.checked_add(1) != Some(requested) {
                            return Err("Reused or out-of-order navigation identity".into());
                        }
                        serial = requested;
                        if let Err(error) = Url::parse(&url)
                            .map_err(|e| e.to_string())
                            .and_then(|url| view.load_form_for_navigation(url, requested, form))
                        {
                            view.stop_for_navigation(requested);
                            report_commit(&view, serial)?;
                            write(&protocol::content_event(
                                version,
                                document_context(&view, serial, version),
                                ContentEvent::Notice(error),
                            ))?;
                        }
                    }
                    Command::Resize {
                        width,
                        height,
                        scale,
                        zoom,
                        dark,
                    } => {
                        protocol::frame_bytes(width, height)?;
                        viewport = (width, height, scale, zoom, dark);
                        view.set_viewport(config(viewport));
                    }
                    Command::Click { x, y } => view.click(x, y),
                    Command::Pointer {
                        kind,
                        x,
                        y,
                        button,
                        buttons,
                        modifiers,
                        delta_x,
                        delta_y,
                    } => {
                        let kind = match kind.as_str() {
                            "move" => Some(PointerKind::Move),
                            "down" => Some(PointerKind::Down),
                            "up" => Some(PointerKind::Up),
                            "leave" => Some(PointerKind::Leave),
                            "wheel" => Some(PointerKind::Wheel),
                            _ => None,
                        };
                        if let Some(kind) = kind
                            && x.is_finite()
                            && y.is_finite()
                            && delta_x.is_finite()
                            && delta_y.is_finite()
                        {
                            view.pointer(Pointer {
                                kind,
                                x,
                                y,
                                button,
                                buttons,
                                modifiers,
                                delta_x,
                                delta_y,
                            });
                        }
                    }
                    Command::Traverse(delta) => view.traverse(delta),
                    // A late answer after the dialog timed out.
                    Command::DialogReply(_) => {}
                    Command::Key {
                        key,
                        code,
                        text,
                        pressed,
                        modifiers,
                        repeat,
                    } => {
                        use keyboard_types::{Code, Key, Location, Modifiers};
                        use wega_engine::events::{BlitzKeyEvent, KeyState};
                        let mut flags = Modifiers::empty();
                        for (bit, flag) in [
                            (1, Modifiers::SHIFT),
                            (2, Modifiers::CONTROL),
                            (4, Modifiers::ALT),
                            (8, Modifiers::META),
                        ] {
                            if modifiers & bit != 0 {
                                flags.insert(flag);
                            }
                        }
                        view.key(BlitzKeyEvent {
                            key: key.parse().unwrap_or(Key::Character(key)),
                            code: code.parse().unwrap_or(Code::Unidentified),
                            text: text.map(Into::into),
                            state: if pressed {
                                KeyState::Pressed
                            } else {
                                KeyState::Released
                            },
                            location: Location::Standard,
                            modifiers: flags,
                            is_auto_repeating: repeat,
                            is_composing: false,
                        });
                    }
                    Command::Ime {
                        text,
                        preedit,
                        cursor,
                    } => view.ime(if preedit {
                        wega_engine::events::BlitzImeEvent::Preedit(text, cursor)
                    } else {
                        wega_engine::events::BlitzImeEvent::Commit(text)
                    }),
                    Command::Scroll {
                        x,
                        y,
                        pointer_x,
                        pointer_y,
                    } => view.scroll_at(x, y, pointer_x, pointer_y),
                    Command::FrameConsumed { slot, sequence } => {
                        if let Some(credit) = credits.get_mut(slot as usize)
                            && *credit == Some(sequence)
                        {
                            *credit = None;
                        }
                    }
                    Command::Freeze(value) => {
                        frozen = value;
                        view.freeze(value);
                        sampled = std::time::Instant::now() - interval;
                    }
                    Command::Stop => view.stop(),
                    Command::Redraw => view.request_redraw(),
                    Command::ClearHistory => view.clear_history(),
                    Command::Policy {
                        offline,
                        blocked_hosts,
                        allowed_hosts,
                        user_script,
                    } => {
                        engine.set_policy(NetworkPolicy {
                            offline,
                            blocked_hosts,
                            allowed_hosts,
                            allow_loopback: true,
                            ..Default::default()
                        });
                        view.set_user_script(user_script);
                        // Apply live permissions without discarding the current DOM/input state.
                    }
                    Command::Evaluate(source) => {
                        let result = view.evaluate_json(&source);
                        let event = match result {
                            Ok(value) => Event::Evaluated { value, error: None },
                            Err(error) => Event::Evaluated {
                                value: String::new(),
                                error: Some(error),
                            },
                        };
                        write(&event)?;
                    }
                    Command::Init { .. } => {
                        return Err("Worker was initialized more than once".into());
                    }
                    Command::EnableAccessibility(enabled) => {
                        view.set_accessibility_enabled(enabled);
                    }
                    Command::AccessibilityAction {
                        action,
                        target,
                        data,
                    } => {
                        view.accessibility_action(&action, target, data.as_deref());
                    }
                    Command::FileSelected { id, paths } => {
                        view.file_selected(id, paths);
                    }
                    Command::Copy => {
                        view.copy();
                    }
                    Command::Cut => {
                        view.cut();
                    }
                    Command::Paste(text) => {
                        view.paste(&text);
                    }
                    Command::SelectAll => {
                        view.select_all();
                    }
                    Command::FindInPage {
                        query,
                        backwards,
                        case_sensitive,
                    } => {
                        view.find_in_page(&query, backwards, case_sensitive);
                    }
                    Command::MediaSessionAction(action) => {
                        view.notify_media_session_action(action);
                    }
                    Command::AnswerPermission { id, allow } => {
                        view.answer_permission(id, allow);
                    }
                    Command::RevokePermission { origin, feature } => {
                        view.revoke_permission(&origin, feature);
                    }
                    Command::ExitFullscreen => {
                        view.exit_fullscreen();
                    }
                }
            }
        }
    }
    drop(view);
    drop(engine);
    if version >= 10 {
        write(&Event::ShutdownComplete)?;
    }
    Ok(())
}
