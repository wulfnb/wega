//! A real page in the independently built Blitz/V8 worker. IPC never blocks the UI.
use crate::engine::Wake;
use std::{
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
};
use wega::{
    engine_protocol::{
        self as protocol, Command as Request, ContentEvent, DialogId, DocumentContext, ErrorCode,
        Event, ProtocolError, RequestContext,
        authority::{FrameAuthority, Principal, TrustedRequest},
        identity::{FrameId, ProcessSessionId, SessionIdentity, TabId},
        inspector::{
            self, GrantToken, InspectorArgs, InspectorCommand, InspectorError, InspectorErrorCode,
            InspectorEvent, InspectorPayload, InspectorRequest, InspectorSessionId, TargetId,
            policy,
            session::{Completed, HostSessions, SessionIssuer},
        },
        lifecycle::Lifecycle,
        requests::{DocumentRequests, PendingRequest, RequestKind},
    },
    model::Policy,
    navigation::NavigationPort,
};
use winit::event_loop::EventLoopProxy;

// The test harness serves deterministic pages on localhost. This host-side
// opt-in is limited to debug/harness builds and scrubbed from worker environments.
fn test_loopback_allowed() -> bool {
    (cfg!(debug_assertions) || cfg!(feature = "test-harness"))
        && std::env::var_os("WEGA_TEST_ALLOW_LOOPBACK").is_some_and(|value| value == "1")
}

pub(crate) fn executable() -> Option<PathBuf> {
    let path = std::env::var_os("WEGA_ENGINE_BINARY")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe().ok()?.parent().map(|p| {
                if cfg!(target_os = "macos")
                    && let Some(contents) = p.parent()
                {
                    let helper =
                        contents.join("Helpers/WegaContent.app/Contents/MacOS/wega-engine");
                    if helper.is_file() {
                        return helper;
                    }
                }
                p.join(if cfg!(windows) {
                    "wega-engine.exe"
                } else {
                    "wega-engine"
                })
            })
        })?;
    path.is_file().then_some(path)
}
/// A blocking `alert`, `confirm` or `prompt` the page is waiting on.
#[derive(Clone, Debug)]
pub(crate) struct Dialog {
    pub requester: TrustedRequest,
    pub context: DocumentContext,
    pub id: DialogId,
    pub kind: String,
    pub message: String,
    pub default: String,
}
#[derive(Default)]
pub(crate) struct Snapshot {
    /// Resource and containment failures require an explicit restart, not automatic fallback.
    pub recovery_reason: Option<String>,
    pub authority: Option<FrameAuthority>,
    pub authorities: std::collections::BTreeMap<
        protocol::identity::FrameId,
        protocol::authority::FrameAuthority,
    >,
    pub grants: std::collections::BTreeSet<protocol::permissions::PermissionFeature>,
    pub lifecycle: Lifecycle,
    pub native: std::collections::VecDeque<(TrustedRequest, ContentEvent)>,
    last_dialog: u64,
    pub page_checks: Vec<(RequestContext, u64, bool)>,
    pub requests: DocumentRequests,
    pub capabilities: Vec<protocol::Capability>,
    pub evaluations: std::collections::VecDeque<(RequestContext, Result<String, ProtocolError>)>,
    pub harness_results: std::collections::VecDeque<(RequestContext, Result<Event, ProtocolError>)>,
    pub rss_bytes: Option<u64>,
    pub interacted: bool,
    pub compatibility: Option<String>,
    pub fallback_reported: bool,
    pub url: String,
    pub title: String,
    pub nodes: usize,
    pub js_heap: usize,
    pub notices: std::collections::VecDeque<String>,
    pub frame: Option<(u32, u32, Arc<[u8]>)>,
    pub last_frame: Option<(u32, u32, Arc<[u8]>)>,
    pub capture: Option<PathBuf>,
    pub capture_result: Option<Result<(), String>>,
    pub visited: Option<(String, String)>,
    pub evaluated: Option<Result<String, String>>,
    /// The page's own history (pushState, fragments) can go back / forward.
    pub document_back: bool,
    pub document_forward: bool,
    pub cursor: Option<String>,
    pub dialog: Option<Dialog>,
    pub accessibility: Option<String>,
    pub accessibility_enabled: bool,
    pub pending_file_dialog: Option<(u64, bool, Vec<String>)>,
    /// The POST form whose answer is the current document.
    pub form_document: Option<(url::Url, u64)>,
    pub find_result: Option<(u32, u32, String)>,
    pub frame_tree: Option<protocol::browsing::FrameTree>,
    /// Browser-owned inspector authority and bounded inbound queues for this process.
    /// Lives here so it is destroyed with the process it protects.
    pub inspector: Option<HostSessions>,
}

/// What the UI thread reads on a tick: drained results/events and the current stamp.
#[derive(Debug)]
pub(crate) struct InspectorPoll {
    pub document: DocumentContext,
    /// The process is gone or closing; the session cannot be used again.
    pub closed: bool,
    pub results: Vec<Completed>,
    pub events: Vec<InspectorEvent>,
    /// Console-stream events (messages, exceptions, context changes, loss markers).
    pub console: Vec<InspectorEvent>,
    /// The document a live evaluation grant covers, and whether it overrides the opaque-origin
    /// policy. Read from the browser's own registry, never from the engine.
    pub grant: Option<(DocumentContext, bool)>,
    /// The document a live **mutation** grant covers (editing enabled), from the browser's own
    /// registry. Independent of `grant`.
    pub mutation: Option<DocumentContext>,
}

impl Snapshot {
    pub fn accepts_requester(&self, requester: &TrustedRequest) -> bool {
        self.accepts_context(requester.document)
            && self
                .authority
                .as_ref()
                .and_then(|authority| authority.resolve(requester.document))
                .as_ref()
                == Some(requester)
    }

    fn queue_native(&mut self, context: DocumentContext, event: ContentEvent) {
        if self.native.len() < 32
            && let Some(requester) = self
                .authority
                .as_ref()
                .and_then(|authority| authority.resolve(context))
        {
            self.native.push_back((requester, event));
        }
    }
    pub fn accepts_context(&self, context: DocumentContext) -> bool {
        self.lifecycle.accepts_content()
            && context.document == self.requests.document()
            && context.revision == self.requests.revision()
    }

    #[cfg(test)]
    fn bind_document(
        &mut self,
        serial: u64,
        revision: protocol::DocumentRevision,
    ) -> Result<(), String> {
        self.bind_principal(
            serial,
            revision,
            Principal {
                origin: protocol::authority::Origin::Opaque,
                top_level_site: None,
            },
        )
    }

    fn bind_principal(
        &mut self,
        serial: u64,
        revision: protocol::DocumentRevision,
        principal: Principal,
    ) -> Result<(), String> {
        if serial != self.requests.document().0 || !self.lifecycle.accepts_requests() {
            return Ok(());
        }
        if self.lifecycle.accepts_content() && revision == self.requests.revision() {
            return Ok(());
        }
        let cancelled = self
            .requests
            .commit(revision)
            .map_err(|error| error.message)?;
        self.lifecycle.commit();
        if let Some(authority) = &mut self.authority {
            authority.bind(
                DocumentContext {
                    document: self.requests.document(),
                    revision,
                },
                principal.clone(),
            );
            if let Some(root_auth) = self.authorities.get_mut(&protocol::identity::FrameId(1)) {
                root_auth.bind(
                    DocumentContext {
                        document: self.requests.document(),
                        revision,
                    },
                    principal,
                );
            }
            if let Ok(parsed_url) = url::Url::parse(&self.url) {
                let context_key = protocol::browsing::ContextKey {
                    session: authority.session(),
                    document: DocumentContext {
                        document: self.requests.document(),
                        revision,
                    },
                };
                self.frame_tree = protocol::browsing::FrameTree::new(context_key, parsed_url).ok();
            }
        }
        // Evaluation authority and console history belong to the document that is gone.
        if let Some(sessions) = &mut self.inspector {
            sessions.document_changed();
        }
        self.native.clear();
        self.grants.clear();
        self.evaluated = None;
        self.frame = None;
        self.last_frame = None;
        self.dialog = None;
        self.cursor = None;
        self.accessibility = None;
        self.accessibility_enabled = false;
        self.compatibility = None;
        self.fallback_reported = false;
        for request in cancelled {
            self.request_failed(
                request,
                ProtocolError::new(ErrorCode::StaleDocument, "Document was replaced"),
            );
        }
        Ok(())
    }

    /// Returns a denial to send when a stale/replayed prompt must be unblocked.
    fn content_event(
        &mut self,
        context: DocumentContext,
        event: ContentEvent,
    ) -> Option<(DocumentContext, DialogId)> {
        if !self.accepts_context(context) {
            return if let ContentEvent::Dialog { id, .. } = event {
                Some((context, id))
            } else {
                None
            };
        }
        match event {
            ContentEvent::Dialog {
                id,
                kind,
                message,
                default,
            } => {
                let Some(requester) = self
                    .authority
                    .as_ref()
                    .and_then(|authority| authority.resolve(context))
                else {
                    return Some((context, id));
                };
                if id.0 <= self.last_dialog {
                    if self
                        .dialog
                        .as_ref()
                        .is_some_and(|dialog| dialog.context == context && dialog.id == id)
                    {
                        return None;
                    }
                    return Some((context, id));
                }
                self.last_dialog = id.0;
                self.dialog = Some(Dialog {
                    requester,
                    context,
                    id,
                    kind,
                    message,
                    default,
                });
            }
            ContentEvent::FormDocument { url, form } => {
                self.form_document = url::Url::parse(&url)
                    .ok()
                    .filter(|url| matches!(url.scheme(), "http" | "https"))
                    .map(|url| (url, form));
            }
            ContentEvent::DialogClosed(id) => {
                if self
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.context == context && dialog.id == id)
                {
                    self.dialog = None;
                }
            }
            // Unactivated or replayed popup requests never reach the native UI.
            ContentEvent::OpenWindow(_) => {}
            ContentEvent::ActivatedOpenWindow { url, activation } => {
                if self.native.len() < 32
                    && self.authority.as_ref().is_some_and(|authority| {
                        authority.has_activation(context, activation, std::time::Instant::now())
                    })
                {
                    self.queue_native(
                        context,
                        ContentEvent::ActivatedOpenWindow { url, activation },
                    );
                }
            }
            ContentEvent::Accessibility(ref json) => {
                self.accessibility = Some(json.clone());
                self.queue_native(context, event);
            }
            ContentEvent::FileDialog {
                id,
                multiple,
                ref accept,
            } => {
                self.pending_file_dialog = Some((id, multiple, accept.clone()));
                self.queue_native(context, event);
            }
            event => {
                self.queue_native(context, event);
            }
        }
        None
    }

    pub fn take_native_events(&mut self, active: bool) -> Vec<(TrustedRequest, ContentEvent)> {
        let events = std::mem::take(&mut self.native);
        let mut ready = Vec::new();
        for (requester, event) in events {
            let context = requester.document;
            if !self.accepts_requester(&requester) {
                continue;
            }
            if active || matches!(&event, ContentEvent::Download { .. }) {
                if let ContentEvent::ActivatedOpenWindow { activation, .. } = &event
                    && !self.authority.as_mut().is_some_and(|authority| {
                        authority.consume_activation(
                            context,
                            *activation,
                            std::time::Instant::now(),
                        )
                    })
                {
                    continue;
                }
                ready.push((requester, event));
            } else {
                self.native.push_back((requester, event));
            }
        }
        ready
    }
    pub fn take_page_checks(&mut self) -> Vec<(u64, bool)> {
        let document = self.requests.document();
        let revision = self.requests.revision();
        self.page_checks
            .drain(..)
            .map(|(context, request, dirty)| {
                (
                    request,
                    dirty || context.document != document || context.revision != revision,
                )
            })
            .collect()
    }

    fn evaluation_result(
        &mut self,
        context: RequestContext,
        result: Result<String, ProtocolError>,
    ) {
        self.evaluated = Some(result.clone().map_err(|error| error.message));
        if self.evaluations.len() == protocol::requests::MAX_PENDING {
            self.evaluations.pop_front();
        }
        self.evaluations.push_back((context, result));
    }

    fn request_failed(&mut self, request: PendingRequest, error: ProtocolError) {
        match request.kind {
            RequestKind::Evaluate => self.evaluation_result(request.context, Err(error)),
            RequestKind::PageState(browser_request) => {
                if self.page_checks.len() < protocol::requests::MAX_PENDING {
                    self.page_checks
                        .push((request.context, browser_request, true));
                }
            }
            RequestKind::Capture | RequestKind::Navigate => {
                self.harness_result(request.context, Err(error))
            }
            RequestKind::Inspector { session, command } => {
                if let Some(sessions) = &mut self.inspector {
                    sessions.complete(session, command, Err(InspectorError::from(&error)));
                }
            }
        }
    }

    /// A reply from the content process. Late, duplicate, cross-session and mismatched
    /// replies are dropped; none of them is a protocol violation worth killing the page for.
    fn inspector_response(
        &mut self,
        context: RequestContext,
        session: InspectorSessionId,
        result: Result<inspector::InspectorResponse, InspectorError>,
    ) {
        let Some(request) = self.requests.take(context) else {
            return;
        };
        match request.kind {
            RequestKind::Inspector {
                session: expected,
                command,
            } if expected == session => {
                let result = if request.deadline <= std::time::Instant::now() {
                    Err(InspectorError::new(
                        InspectorErrorCode::Timeout,
                        "Inspector request timed out",
                    ))
                } else {
                    result
                };
                if let Some(sessions) = &mut self.inspector {
                    sessions.complete(session, command, result);
                }
            }
            _ => self.request_failed(
                request,
                ProtocolError::new(ErrorCode::InvalidRequest, "Mismatched inspector response"),
            ),
        }
    }

    fn inspector_event(
        &mut self,
        context: DocumentContext,
        session: InspectorSessionId,
        seq: u64,
        event: InspectorEvent,
    ) {
        if !self.accepts_context(context) {
            return;
        }
        if let Some(sessions) = &mut self.inspector {
            sessions.event(session, seq, event);
        }
    }

    /// The committed security principal of the current document, from the browser's own
    /// `FrameAuthority` (bound at commit from the broker's observation). `None` when the document
    /// is not committed, was replaced, or was never bound. It is never read from the renderer.
    fn current_principal(&self) -> Option<(DocumentContext, protocol::authority::Principal)> {
        let context = DocumentContext {
            document: self.requests.document(),
            revision: self.requests.revision(),
        };
        if !self.lifecycle.accepts_content() {
            return None;
        }
        self.authority
            .as_ref()?
            .resolve(context)
            .map(|trusted| (context, trusted.principal))
    }

    /// The grant decision: from the committed principal, with the user's explicit override only
    /// for an opaque one. Returns what to record and what to send.
    fn frame_principal(
        &self,
        frame: Option<FrameId>,
    ) -> Option<(DocumentContext, protocol::authority::Principal)> {
        match frame {
            None => self.current_principal(),
            Some(f) => {
                if let Some(auth) = self.authorities.get(&f) {
                    auth.current()
                } else {
                    self.current_principal()
                }
            }
        }
    }

    fn evaluation_scope(
        &self,
        opaque_override: bool,
    ) -> Result<
        (
            DocumentContext,
            protocol::authority::Principal,
            policy::GrantScope,
        ),
        InspectorError,
    > {
        self.evaluation_scope_for_frame(opaque_override, None)
    }

    fn evaluation_scope_for_frame(
        &self,
        opaque_override: bool,
        frame: Option<FrameId>,
    ) -> Result<
        (
            DocumentContext,
            protocol::authority::Principal,
            policy::GrantScope,
        ),
        InspectorError,
    > {
        let current = self.frame_principal(frame);
        let scope = policy::authorise(
            current.as_ref().map(|(_, principal)| principal),
            opaque_override,
        )?;
        let (context, principal) = current.ok_or_else(|| {
            InspectorError::new(InspectorErrorCode::PolicyDenied, "No committed principal")
        })?;
        Ok((context, principal, scope))
    }

    fn mutation_token_for_frame(
        &self,
        session: InspectorSessionId,
        frame: Option<FrameId>,
    ) -> Option<GrantToken> {
        let (context, principal) = self.frame_principal(frame)?;
        self.inspector
            .as_ref()?
            .mutation_grant_for(session, context, &principal)
    }

    /// The token to send for an evaluation, only if the grant was issued for this session, this
    /// document and **the principal the document has right now** (a document re-bound to another
    /// principal, or no longer bound at all, gets nothing).
    fn evaluation_token(&self, session: InspectorSessionId) -> Option<GrantToken> {
        let (context, principal) = self.current_principal()?;
        self.inspector
            .as_ref()?
            .grant_for(session, context, &principal)
    }

    /// Like [`Self::evaluation_token`], for the separate mutation grant.
    #[allow(dead_code)]
    fn mutation_token(&self, session: InspectorSessionId) -> Option<GrantToken> {
        self.mutation_token_for_frame(session, None)
    }

    /// The process is gone: nothing may ever be authorised against it again.
    fn close_inspector(&mut self) {
        if let Some(sessions) = &mut self.inspector {
            sessions.close();
        }
    }

    fn harness_result(&mut self, context: RequestContext, result: Result<Event, ProtocolError>) {
        if self.harness_results.len() == protocol::requests::MAX_PENDING {
            self.harness_results.pop_front();
        }
        self.harness_results.push_back((context, result));
    }
    fn complete_harness(
        &mut self,
        context: RequestContext,
        kind: RequestKind,
        event: Event,
    ) -> Result<(), String> {
        let Some(request) = self.requests.take(context) else {
            return Ok(());
        };
        if request.kind != kind {
            self.request_failed(
                request,
                ProtocolError::new(ErrorCode::InvalidRequest, "Mismatched harness response"),
            );
            return Err("Mismatched harness response".into());
        }
        let result = if request.deadline <= std::time::Instant::now() {
            Err(ProtocolError::new(
                ErrorCode::Timeout,
                "Harness operation timed out",
            ))
        } else {
            Ok(event)
        };
        self.harness_result(context, result);
        Ok(())
    }

    fn cancel_requests(&mut self, error: ProtocolError) {
        for request in self.requests.cancel_all() {
            self.request_failed(request, error.clone());
        }
    }

    pub fn expire_requests(&mut self) -> Vec<RequestContext> {
        let expired = self.requests.expired(std::time::Instant::now());
        let contexts = expired.iter().map(|request| request.context).collect();
        for request in expired {
            self.request_failed(
                request,
                ProtocolError::new(ErrorCode::Timeout, "Document request timed out"),
            );
        }
        contexts
    }
}
pub(crate) struct Page {
    child: wega_platform::process::OwnedProcess,
    _frames: Arc<wega_platform::FrameReader>,
    broker: Arc<wega_network::SessionHandle>,
    _budget: wega_platform::supervision::Ticket,
    requests: Option<mpsc::SyncSender<Request>>,
    pub state: Arc<Mutex<Snapshot>>,
    pub texture: Option<egui::TextureHandle>,
    pub viewport: Option<(u32, u32, f32, f32, bool)>,
    pub zoom: f32,
    /// The text of an open `prompt`.
    pub dialog_input: String,
    pub dialog_input_for: Option<DialogId>,
    history: Vec<String>,
    index: usize,
}
fn failed(state: &Arc<Mutex<Snapshot>>, message: String, proxy: &EventLoopProxy<Wake>) {
    let mut state = state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !state.lifecycle.accepts_requests() {
        return;
    }
    if let Some(authority) = &mut state.authority {
        authority.invalidate();
    }
    wega::diagnostics::report(
        "worker:failure",
        wega::diagnostic_event::Diagnostic::error(
            wega::diagnostic_event::Category::Browser,
            message.clone(),
            None,
        ),
    );
    state.compatibility.get_or_insert_with(|| message.clone());
    state.recovery_reason.get_or_insert_with(|| message.clone());
    state.lifecycle.crash();
    state.close_inspector();
    state.native.clear();
    state.dialog = None;
    state.frame = None;
    state.last_frame = None;
    if state.capture.take().is_some() {
        state.capture_result = Some(Err(message.clone()));
    }
    state.cancel_requests(ProtocolError::new(
        ErrorCode::Cancelled,
        "Content worker stopped",
    ));
    if state.notices.len() < 16 {
        state.notices.push_back(message);
    }
    let _ = proxy.send_event(Wake::Ui);
}
fn accept_frame(
    shared: &Mutex<Snapshot>,
    serial: u64,
    revision: protocol::DocumentRevision,
    width: u32,
    height: u32,
    bytes: Vec<u8>,
) {
    let capture = {
        let mut state = shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if serial != state.requests.document().0
            || revision != state.requests.revision()
            || !state.lifecycle.presents_frames()
        {
            return;
        }
        state.capture.take()
    };
    // PNG encoding must not hold the UI's state lock.
    let result = capture.map(|path| {
        image::save_buffer(path, &bytes, width, height, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())
    });
    let mut state = shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if serial == state.requests.document().0
        && revision == state.requests.revision()
        && state.lifecycle.presents_frames()
    {
        if let Some(result) = result {
            state.capture_result = Some(result);
        }
        let bytes: Arc<[u8]> = bytes.into();
        state.frame = Some((width, height, bytes.clone()));
        state.last_frame = Some((width, height, bytes));
    }
}
pub(crate) fn evaluate_sync_parts(
    requests: &mpsc::SyncSender<Request>,
    state: &Arc<Mutex<Snapshot>>,
    source: &str,
    timeout: std::time::Duration,
) -> Result<String, String> {
    let (request, context) = {
        let mut s = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !s.lifecycle.accepts_requests() {
            return Err("Content worker is stopped".into());
        }
        let context = s
            .requests
            .begin(RequestKind::Evaluate, timeout)
            .map_err(|e| e.message)?;
        s.interacted = true;
        s.evaluated = None;
        (
            Request::EvaluateDocument {
                context,
                source: source.to_string(),
            },
            context,
        )
    };
    requests.send(request).map_err(|e| e.to_string())?;

    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        {
            let mut s = state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = s.evaluations.iter().position(|(c, _)| *c == context) {
                let (_, res) = s.evaluations.remove(pos).unwrap();
                return res.map_err(|e| e.message);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Err("Evaluation timed out".into())
}

impl Page {
    pub fn eval_parts(&self) -> Option<(mpsc::SyncSender<Request>, Arc<Mutex<Snapshot>>)> {
        self.requests
            .as_ref()
            .map(|r| (r.clone(), self.state.clone()))
    }
    #[allow(dead_code)]
    pub fn evaluate_sync(
        &self,
        source: &str,
        timeout: std::time::Duration,
    ) -> Result<String, String> {
        let requests = self.requests.as_ref().ok_or("No request channel")?;
        evaluate_sync_parts(requests, &self.state, source, timeout)
    }
    pub fn cookies(&self) -> Vec<wega_network::CookieEntry> {
        url::Url::parse(&self.url())
            .ok()
            .map(|url| self.broker.cookie_jar().inventory(&url))
            .unwrap_or_default()
    }
    pub fn download_cookies(&self, url: &str) -> Result<String, String> {
        self.broker
            .download_cookies(&url::Url::parse(url).map_err(|error| error.to_string())?)
    }
    pub fn new(
        url: &url::Url,
        policy: &Policy,
        proxy: EventLoopProxy<Wake>,
        profile_dir: &std::path::Path,
        tab: u64,
    ) -> Result<Self, String> {
        let executable = executable()
            .ok_or(
                "Wega's content helper is missing. Reinstall Wega or rebuild its content helper.",
            )?
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let mut command = Command::new(&executable);
        let launch = wega_platform::launch::PreparedLaunch::browser(
            &mut command,
            if cfg!(any(unix, windows)) {
                wega_platform::launch::BrokerTransport::InheritedEndpoint
            } else {
                wega_platform::launch::BrokerTransport::Tcp
            },
        )
        .map_err(|error| error.to_string())?;
        let development = launch.is_development();
        let budget = wega_platform::supervision::Supervisor::shared()?
            .reserve((protocol::MAX_PIXELS * 4 * 2) as u64)
            .map_err(|error| error.to_string())?;
        let broker = Arc::new(wega_network::Broker::shared()?.open_bound_session(
            profile_dir.join("wega-storage"),
            wega_network::Policy {
                offline: policy.offline,
                blocked_hosts: policy.blocked_hosts.clone(),
                allowed_hosts: policy.allowed_hosts.clone(),
                allow_loopback: test_loopback_allowed(),
                ..Default::default()
            },
        )?);
        broker.begin_navigation(url);
        let mut process = [0; 16];
        getrandom::fill(&mut process).map_err(|error| error.to_string())?;
        let identity = SessionIdentity {
            tab: TabId(tab),
            frame: FrameId(1),
            process: ProcessSessionId(process),
            service: Some(broker.identity()),
        };
        identity.validate().map_err(|error| error.message)?;
        let state = Arc::new(Mutex::new(Snapshot {
            inspector: Some(HostSessions::new(TargetId::of(&identity))),
            authority: Some(FrameAuthority::new(identity)),
            authorities: {
                let mut map = std::collections::BTreeMap::new();
                map.insert(FrameId(1), FrameAuthority::new(identity));
                map
            },
            url: url.to_string(),
            notices: if development {
                ["Explicit unsandboxed development worker".to_string()].into()
            } else {
                Default::default()
            },
            ..Default::default()
        }));
        let frames = Arc::new(
            wega_platform::FrameStore::create(protocol::MAX_PIXELS * 4)
                .map_err(|e| e.to_string())?
                .into_reader(),
        );
        let frame_path = frames.path().unwrap().to_string_lossy().into_owned();
        let (broker_address, broker_token) = broker.endpoint();
        #[cfg(any(unix, windows))]
        let channels = broker.inherited_channels(4)?;
        #[cfg(any(unix, windows))]
        let broker_fds = launch
            .inherit_broker_channels(&mut command, &channels)
            .map_err(|error| error.to_string())?;
        #[cfg(not(any(unix, windows)))]
        let broker_fds = Vec::new();
        let broker_address = if broker_fds.is_empty() {
            Some(broker_address)
        } else {
            None
        };
        command.env("MALLOC_ARENA_MAX", "2");
        #[cfg(any(unix, windows))]
        let frame_fd = Some(
            launch
                .inherit_frame_file(
                    &mut command,
                    &frames.try_clone_file().map_err(|error| error.to_string())?,
                )
                .map_err(|error| error.to_string())?,
        );
        #[cfg(not(any(unix, windows)))]
        let frame_fd = None;
        let frame_path = if frame_fd.is_some() {
            None
        } else {
            Some(frame_path)
        };
        // Workers are private to a view, so process-wide V8 flags stay per-view.
        if std::env::var_os("WEGA_ENGINE_LITE").is_some_and(|value| value == "1") {
            command.arg("--lite");
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // Private worker, no console window.
        }
        let child = launch
            .spawn(&mut command)
            .map_err(|e| format!("Cannot start Wega engine: {e}"))?;
        drop(command);
        #[cfg(any(unix, windows))]
        drop(channels);
        let mut child = wega_platform::process::OwnedProcess::new(child, |report| {
            wega::diagnostics::record(
                &format!("worker:{}:exit", report.pid),
                &format!(
                    "Reaped content process: forced={}, status={:?}",
                    report.forced, report.status
                ),
            );
        });
        launch
            .attach(&mut child, budget.worker_memory_limit())
            .map_err(|error| error.to_string())?;
        let budget_state = state.clone();
        let budget_proxy = proxy.clone();
        let budget_broker = broker.clone();
        child.retain_until_exit(frames.clone());
        budget
            .attach(&mut child, move |violation| {
                budget_broker.revoke();
                {
                    let mut state = budget_state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    state.recovery_reason = Some(violation.to_string());
                }
                failed(&budget_state, violation.to_string(), &budget_proxy);
            })
            .map_err(|error| error.to_string())?;
        let worker_id = child.id();
        wega::diagnostics::record(
            &format!("worker:{worker_id}"),
            &format!("Started for {}", url),
        );
        if let Some(stderr) = child.take_stderr() {
            std::thread::spawn(move || {
                wega::diagnostics::drain(&format!("worker:{worker_id}:stderr"), stderr)
            });
        }
        let mut stdin = child.take_stdin().ok_or("Missing worker input")?;
        let mut stdout = child.take_stdout().ok_or("Missing worker output")?;
        let (sender, receiver) = mpsc::sync_channel(32);
        let shared = state.clone();
        let writer_proxy = proxy.clone();
        let writer_broker = broker.clone();
        let writer_budget = budget.clone();
        std::thread::spawn(move || {
            'commands: while let Ok(request) = receiver.recv() {
                if let Some(context) = protocol::scoped_context(&request) {
                    let (admitted, expired, cancellation) = {
                        let mut state = shared
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let expired = state.expire_requests();
                        (
                            state.requests.contains(context),
                            expired,
                            state
                                .capabilities
                                .contains(&protocol::Capability::QueuedCancellation),
                        )
                    };
                    if cancellation {
                        for context in expired {
                            if let Err(error) = protocol::write(
                                &mut stdin,
                                &identity.command(Request::CancelRequest(context)),
                            ) {
                                writer_broker.revoke();
                                writer_budget.terminate();
                                failed(
                                    &shared,
                                    format!("Wega engine cancellation failed: {error}"),
                                    &writer_proxy,
                                );
                                break 'commands;
                            }
                        }
                    }
                    if !admitted {
                        let _ = writer_proxy.send_event(Wake::Ui);
                        continue;
                    }
                }
                if let Request::LoadForm {
                    url,
                    resubmit: true,
                    ..
                } = &request
                    && let Ok(url) = url::Url::parse(url)
                {
                    writer_broker.begin_resubmission(&url);
                } else if let Request::Load { url, .. } | Request::LoadForm { url, .. } = &request
                    && let Ok(url) = url::Url::parse(url)
                {
                    writer_broker.begin_navigation(&url);
                }
                let packet = if matches!(request, Request::Init { .. }) {
                    request
                } else {
                    identity.command(request)
                };
                if let Err(error) = protocol::write(&mut stdin, &packet) {
                    writer_broker.revoke();
                    writer_budget.terminate();
                    failed(
                        &shared,
                        format!("Wega engine connection failed: {error}"),
                        &writer_proxy,
                    );
                    break;
                }
            }
        });
        let shared = state.clone();
        let reader_frames = frames.clone();
        let acknowledgements = sender.clone();
        let reader_broker = broker.clone();
        let reader_budget = budget.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let mut ready = false;
                while let Some(event) =
                    protocol::read::<Event>(&mut stdout).map_err(|e| e.to_string())?
                {
                    let event = identity
                        .receive_event(event)
                        .map_err(|error| error.message)?;
                    if !ready {
                        if !matches!(
                            event,
                            Event::Ready {
                                version: protocol::VERSION
                            }
                        ) {
                            return Err("Incompatible Wega engine worker".into());
                        }
                        ready = true;
                        reader_budget.ready();
                        shared
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .lifecycle
                            .ready();
                        continue;
                    }
                    match event {
                        Event::ShutdownComplete => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if !state.lifecycle.acknowledge_close() {
                                return Err("Unrequested worker shutdown acknowledgement".into());
                            }
                        }
                        Event::Content { context, event } => {
                            if let ContentEvent::ScriptStopped(reason) = &event
                                && shared
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                                    .accepts_context(context)
                            {
                                return Err(format!(
                                    "Script execution stopped: {}",
                                    reason.chars().take(4096).collect::<String>()
                                ));
                            }

                            if let ContentEvent::Notice(message)
                            | ContentEvent::Compatibility(message) = &event
                            {
                                wega::diagnostics::record(
                                    &format!(
                                        "worker:{worker_id}:document:{}:{}",
                                        context.document.0, context.revision.0
                                    ),
                                    message,
                                );
                            }
                            let denial = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .content_event(context, event);
                            if let Some((context, id)) = denial {
                                acknowledgements
                                    .send(Request::AnswerDialog {
                                        context,
                                        id,
                                        value: None,
                                    })
                                    .map_err(|_| "Worker closed before stale dialog denial")?;
                            }
                        }
                        Event::DocumentCommitted {
                            serial,
                            revision,
                            url,
                        } => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if serial == state.requests.document().0
                                && state.lifecycle.accepts_requests()
                                && (!state.lifecycle.accepts_content()
                                    || revision != state.requests.revision())
                            {
                                state.bind_principal(
                                    serial,
                                    revision,
                                    reader_broker.take_committed_principal(url.as_deref()),
                                )?;
                            }
                        }
                        Event::Capabilities { version, supported } => {
                            if version != protocol::VERSION {
                                return Err("Capability version mismatch".into());
                            }
                            shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .capabilities = supported;
                        }
                        Event::DocumentState { context, dirty } => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if let Some(request) = state.requests.take(context) {
                                let RequestKind::PageState(browser_request) = request.kind else {
                                    state.request_failed(
                                        request,
                                        ProtocolError::new(
                                            ErrorCode::InvalidRequest,
                                            "Mismatched page-state response",
                                        ),
                                    );
                                    return Err("Mismatched page-state response".into());
                                };
                                if state.page_checks.len() < protocol::requests::MAX_PENDING {
                                    state.page_checks.push((
                                        context,
                                        browser_request,
                                        dirty || request.deadline <= std::time::Instant::now(),
                                    ));
                                }
                            }
                        }
                        Event::DocumentEvaluated { context, result } => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if let Some(request) = state.requests.take(context) {
                                if request.kind != RequestKind::Evaluate {
                                    state.request_failed(
                                        request,
                                        ProtocolError::new(
                                            ErrorCode::InvalidRequest,
                                            "Mismatched evaluation response",
                                        ),
                                    );
                                    return Err("Mismatched evaluation response".into());
                                }
                                let result = if request.deadline <= std::time::Instant::now() {
                                    Err(ProtocolError::new(
                                        ErrorCode::Timeout,
                                        "Evaluation timed out",
                                    ))
                                } else if result
                                    .as_ref()
                                    .is_ok_and(|value| value.len() > protocol::MAX_RESULT_BYTES)
                                {
                                    Err(ProtocolError::new(
                                        ErrorCode::ResourceLimit,
                                        "Evaluation result exceeds the IPC budget",
                                    ))
                                } else {
                                    result.map_err(|error| {
                                        ProtocolError::new(error.code, error.message)
                                    })
                                };
                                state.evaluation_result(context, result);
                            }
                        }
                        Event::RequestFailed { context, error } => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if let Some(request) = state.requests.take(context) {
                                state.request_failed(request, error);
                            }
                        }
                        Event::DocumentCaptured {
                            context,
                            width,
                            height,
                            hash,
                        } => {
                            protocol::frame_bytes(width, height)
                                .map_err(|error| error.to_string())?;
                            if hash.len() != 64
                                || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
                            {
                                return Err("Invalid capture digest".into());
                            }
                            shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .complete_harness(
                                    context,
                                    RequestKind::Capture,
                                    Event::DocumentCaptured {
                                        context,
                                        width,
                                        height,
                                        hash,
                                    },
                                )?;
                        }
                        Event::DocumentNavigated { context, status } => {
                            shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .complete_harness(
                                    context,
                                    RequestKind::Navigate,
                                    Event::DocumentNavigated { context, status },
                                )?;
                        }
                        Event::Diagnostic { context, record } => {
                            let state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if state.lifecycle.accepts_requests()
                                && context.is_none_or(|context| state.accepts_context(context))
                            {
                                wega::diagnostics::record(
                                    &format!("worker:{worker_id}:diagnostic"),
                                    &format!(
                                        "{:?}: {}",
                                        record.level,
                                        record.message.chars().take(4096).collect::<String>()
                                    ),
                                );
                            }
                        }
                        Event::PageState { .. } | Event::Evaluated { .. } => {
                            return Err("Unscoped worker response".into());
                        }
                        Event::SharedFrame {
                            serial,
                            revision,
                            width,
                            height,
                            slot,
                            sequence,
                        } => {
                            let size =
                                protocol::frame_bytes(width, height).map_err(|e| e.to_string())?;
                            // Acknowledge stale/frozen frames without faulting their pages back in.
                            let accepted = {
                                let state = shared
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                                serial == state.requests.document().0
                                    && revision == state.requests.revision()
                                    && state.lifecycle.presents_frames()
                            };
                            // No UI lock or host mmap spans untrusted backing I/O.
                            // accept_frame revalidates the scope after the copy.
                            let bytes = if accepted {
                                std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
                                Some(
                                    reader_frames
                                        .read_slot(slot as usize, size)
                                        .map_err(|e| e.to_string())?,
                                )
                            } else {
                                None
                            };
                            acknowledgements
                                .send(Request::FrameConsumed { slot, sequence })
                                .map_err(|_| "Worker closed before frame acknowledgement")?;
                            if let Some(bytes) = bytes {
                                accept_frame(&shared, serial, revision, width, height, bytes);
                            }
                        }
                        Event::Compatibility { .. } => {
                            return Err("Unscoped compatibility event".into());
                        }
                        Event::InspectorResponse {
                            context,
                            session,
                            result,
                        } => {
                            shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .inspector_response(context, session, result);
                        }
                        Event::InspectorEvent {
                            context,
                            session,
                            seq,
                            event,
                        } => {
                            shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .inspector_event(context, session, seq, event);
                        }
                        Event::Frame {
                            serial,
                            revision,
                            width,
                            height,
                        } => {
                            let mut bytes = vec![
                                0;
                                protocol::frame_bytes(width, height)
                                    .map_err(|e| e.to_string())?
                            ];
                            stdout.read_exact(&mut bytes).map_err(|e| e.to_string())?;
                            accept_frame(&shared, serial, revision, width, height, bytes);
                        }
                        Event::State {
                            serial,
                            rss_bytes: _,
                            url,
                            title,
                            loading,
                            nodes,
                            js_heap,
                            back,
                            forward,
                        } => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if serial != state.requests.document().0
                                || !state.lifecycle.accepts_requests()
                            {
                                continue;
                            }
                            state.rss_bytes = reader_budget.resident_bytes();
                            state.document_back = back;
                            state.document_forward = forward;
                            if state.lifecycle.loading()
                                && !loading
                                && state.lifecycle.accepts_content()
                            {
                                state.visited = Some((url.clone(), title.clone()));
                            }
                            state.url = url;
                            state.title = title;
                            state.lifecycle.observe_loading(loading);
                            state.nodes = nodes;
                            state.js_heap = js_heap;
                        }
                        Event::Notice(_)
                        | Event::Navigate(_)
                        | Event::Download { .. }
                        | Event::OpenWindow(_)
                        | Event::TraverseUnhandled(_)
                        | Event::Cursor(_)
                        | Event::Dialog { .. } => return Err("Unscoped content event".into()),
                        // Connect FrameTree to browser supervisor and authority
                        Event::FrameAttached {
                            parent,
                            frame,
                            url: frame_url,
                            name: _,
                            sandbox,
                        } => {
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            let child_ident = SessionIdentity { frame, ..identity };
                            state
                                .authorities
                                .insert(frame, FrameAuthority::new(child_ident));
                            let doc_context = DocumentContext {
                                document: state.requests.document(),
                                revision: state.requests.revision(),
                            };
                            if let Some(tree) = &mut state.frame_tree {
                                let sandbox_policy =
                                    protocol::browsing::Sandbox::parse(sandbox.as_deref());
                                let parent_key = protocol::browsing::ContextKey {
                                    session: SessionIdentity {
                                        frame: parent,
                                        ..identity
                                    },
                                    document: doc_context,
                                };
                                let _ =
                                    tree.attach(parent_key, frame.0, &frame_url, sandbox_policy);
                            }
                        }
                        Event::FrameDetached { frame } => {
                            reader_broker.detach_frame(frame.0);
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            state.authorities.remove(&frame);
                            let doc_context = DocumentContext {
                                document: state.requests.document(),
                                revision: state.requests.revision(),
                            };
                            if let Some(tree) = &mut state.frame_tree {
                                let parent_key = protocol::browsing::ContextKey {
                                    session: identity,
                                    document: doc_context,
                                };
                                let _ = tree.detach(parent_key, frame);
                            }
                        }
                        Event::FrameNavigated {
                            frame,
                            url: nav_url,
                            origin: _,
                        } => {
                            let committed = reader_broker
                                .take_frame_committed_principal(frame.0, Some(&nav_url));
                            let mut state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            let next_rev = state.requests.revision();
                            let child_context = DocumentContext {
                                document: protocol::DocumentId(frame.0),
                                revision: next_rev,
                            };
                            if let Some(auth) = state.authorities.get_mut(&frame) {
                                auth.bind(child_context, committed);
                            } else {
                                let mut auth =
                                    FrameAuthority::new(SessionIdentity { frame, ..identity });
                                auth.bind(child_context, committed);
                                state.authorities.insert(frame, auth);
                            }
                            if let Some(tree) = &mut state.frame_tree
                                && let Ok(parsed) = url::Url::parse(&nav_url)
                            {
                                let child_key = protocol::browsing::ContextKey {
                                    session: SessionIdentity { frame, ..identity },
                                    document: child_context,
                                };
                                let _ = tree.commit(frame, parsed, child_key);
                            }
                        }
                        Event::FramePostMessage {
                            source,
                            target,
                            origin,
                            target_origin,
                            message,
                        } => {
                            let state = shared
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if let Some(tree) = &state.frame_tree {
                                let source_key = protocol::browsing::ContextKey {
                                    session: SessionIdentity {
                                        frame: source,
                                        ..identity
                                    },
                                    document: DocumentContext {
                                        document: state.requests.document(),
                                        revision: state.requests.revision(),
                                    },
                                };
                                if let Ok(msg) = tree.message(
                                    source_key,
                                    target,
                                    target_origin.as_deref(),
                                    message.as_bytes().to_vec(),
                                ) && tree.accepts_message(&msg)
                                {
                                    let _ = acknowledgements.send(Request::FramePostMessage {
                                        target,
                                        origin,
                                        target_origin,
                                        message,
                                    });
                                }
                            }
                        }
                        Event::Ready { .. } | Event::Session { .. } => {
                            return Err("Unexpected worker handshake/envelope".into());
                        }
                    }
                    let _ = proxy.send_event(Wake::Ui);
                }
                Err("Wega engine stopped. Reload this page or restart the tab.".into())
            })();
            if let Err(error) = result {
                reader_broker.revoke();
                reader_budget.terminate();
                failed(&shared, error, &proxy);
            }
        });
        let page = Self {
            child,
            _frames: frames,
            broker,
            _budget: budget,
            requests: Some(sender),
            state,
            texture: None,
            viewport: None,
            zoom: 1.0,
            dialog_input: String::new(),
            dialog_input_for: None,
            history: vec![url.to_string()],
            index: 0,
        };
        page.send(Request::Init {
            identity: Some(Box::new(identity)),
            version: protocol::VERSION,
            url: url.to_string(),
            offline: policy.offline,
            blocked_hosts: policy.blocked_hosts.clone(),
            allowed_hosts: policy.allowed_hosts.clone(),
            broker_address,
            broker_token: Some(broker_token),
            broker_fds,
            frame_path,
            frame_fd,
            storage_dir: None,
        })?;
        page.send(Request::Capabilities)?;
        if !policy.user_script.trim().is_empty() {
            let _ = page.send(Request::Policy {
                offline: policy.offline,
                blocked_hosts: policy.blocked_hosts.clone(),
                allowed_hosts: policy.allowed_hosts.clone(),
                user_script: policy.user_script.clone(),
            });
        }
        Ok(page)
    }
    pub fn cancel_queued(&self, contexts: Vec<RequestContext>) {
        if contexts.is_empty() {
            return;
        }
        let supported = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .capabilities
            .contains(&protocol::Capability::QueuedCancellation);
        self.send_cancellations(supported, contexts);
    }

    fn send_cancellations(
        &self,
        supported: bool,
        contexts: impl IntoIterator<Item = RequestContext>,
    ) {
        if !supported {
            return;
        }
        if let Some(sender) = &self.requests {
            for context in contexts {
                // Queue deadlines still apply if the bounded writer queue is full.
                let _ = sender.try_send(Request::CancelRequest(context));
            }
        }
    }

    fn inspector_error(code: InspectorErrorCode, message: &str) -> InspectorError {
        InspectorError::new(code, message)
    }

    /// The target this page's sessions are scoped to (tab, frame, process).
    pub fn frame_tree(&self) -> Vec<protocol::inspector::FrameDescription> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(tree) = &state.frame_tree else {
            return Vec::new();
        };
        let mut list = Vec::new();
        for (id, ctx) in tree.all_contexts() {
            if *id == tree.root() {
                continue;
            }
            list.push(protocol::inspector::FrameDescription {
                key: id.0,
                parent: ctx.parent.map(|p| p.0),
                url: ctx.url.to_string(),
                origin: ctx.origin.serialized().to_string(),
                name: String::new(),
                sandboxed: ctx.sandbox.enabled,
                revision: ctx.key.document.revision.0,
            });
        }
        list
    }

    pub fn inspector_target(&self) -> Option<TargetId> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .inspector
            .as_ref()
            .map(|sessions| sessions.registry().target())
    }

    /// Browser-UI only. Opens a session for this page's process (superseding any previous
    /// one, whose requests are cancelled and which the engine is told to drop) and starts
    /// the attach handshake. Never blocks; the reply is read by `inspector_poll`.
    pub fn inspector_open(&self) -> Result<InspectorSessionId, InspectorError> {
        let (session, superseded, expired) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let expired = state.expire_requests();
            if !state.lifecycle.accepts_requests() {
                return Err(Self::inspector_error(
                    InspectorErrorCode::Unavailable,
                    "Content worker is stopped",
                ));
            }
            let Some(sessions) = state.inspector.as_mut() else {
                return Err(Self::inspector_error(
                    InspectorErrorCode::Unavailable,
                    "Inspector is not available for this page",
                ));
            };
            let (session, superseded) = sessions.open(SessionIssuer::shared())?;
            let mut cancelled = expired;
            if let Some(old) = superseded {
                cancelled.extend(
                    state
                        .requests
                        .cancel_inspector(old)
                        .into_iter()
                        .map(|r| r.context),
                );
            }
            (session, superseded, cancelled)
        };
        self.cancel_queued(expired);
        if let Some(old) = superseded
            && let Some(sender) = &self.requests
        {
            let _ = sender.try_send(Request::InspectorDetach { session: old });
        }
        match self.inspector_request(session, InspectorCommand::Attach) {
            Ok(()) => Ok(session),
            Err(error) => {
                self.inspector_close(session);
                Err(error)
            }
        }
    }

    /// Browser-UI only. Validates `session` against this page's registry before anything is
    /// written, so a stale, forged or other-tab id never reaches the pipe.
    pub fn inspector_request(
        &self,
        session: InspectorSessionId,
        command: InspectorCommand,
    ) -> Result<(), InspectorError> {
        self.inspector_request_args(session, command, InspectorArgs::None)
    }

    /// Browser-UI only. Mint an evaluation grant for `session` and the current document, record
    /// it in this page's registry, and send it to the content process. The token comes from the
    /// OS CSPRNG and exists only in the registry and on the pipe: it is never logged, shown or
    /// handed to any other component.
    pub fn inspector_grant(
        &self,
        session: InspectorSessionId,
        opaque_override: bool,
    ) -> Result<(), InspectorError> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| {
            Self::inspector_error(InspectorErrorCode::Unavailable, "No secure random source")
        })?;
        let token = GrantToken(bytes);
        let scope = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // The decision is made from the committed principal, not from any URL.
            let (document, principal, scope) = state.evaluation_scope(opaque_override)?;
            state
                .inspector
                .as_mut()
                .ok_or_else(|| {
                    Self::inspector_error(InspectorErrorCode::Unavailable, "No inspector")
                })?
                .install_grant(session, document, token, principal, scope.clone())?;
            scope
        };
        let sent = self.inspector_request_args(
            session,
            InspectorCommand::GrantEvaluation,
            InspectorArgs::Grant {
                token,
                opaque_override: scope.opaque_override,
                origin: scope.origin,
            },
        );
        if sent.is_err()
            && let Some(sessions) = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .inspector
                .as_mut()
        {
            sessions.clear_grant();
        }
        sent
    }

    /// The committed principal of the current document (what the Console panel shows).
    pub fn inspector_principal(&self) -> Option<protocol::authority::Principal> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .current_principal()
            .map(|(_, principal)| principal)
    }

    /// Browser-UI only. Withdraw evaluation authority (browser record first, then the engine's).
    pub fn inspector_revoke_evaluation(&self, session: InspectorSessionId) {
        if let Some(sessions) = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .inspector
            .as_mut()
        {
            sessions.clear_grant();
        }
        let _ = self.inspector_request(session, InspectorCommand::RevokeEvaluation);
    }

    /// Browser-UI only. Evaluate in the page's main world. The browser attaches the grant it
    /// holds for *this* session and the *current* document; with none there is nothing to send.
    pub fn inspector_evaluate(
        &self,
        session: InspectorSessionId,
        expression: &str,
    ) -> Result<(), InspectorError> {
        let token = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .evaluation_token(session);
        let Some(grant) = token else {
            return Err(Self::inspector_error(
                InspectorErrorCode::Unauthorized,
                "Evaluation is not enabled for this document",
            ));
        };
        self.inspector_request_args(
            session,
            InspectorCommand::Evaluate,
            InspectorArgs::Evaluate {
                expression: expression.to_string(),
                grant,
            },
        )
    }

    /// Browser-UI only. Mint a **mutation** grant (editing) for `session` and the current
    /// document: a separate token, record and lifecycle from the evaluation grant, decided from
    /// the same committed principal. Only a trusted UI action may call this.
    pub fn inspector_grant_mutation(
        &self,
        session: InspectorSessionId,
        opaque_override: bool,
    ) -> Result<(), InspectorError> {
        self.inspector_grant_mutation_for_frame(session, opaque_override, None)
    }

    pub fn inspector_grant_mutation_for_frame(
        &self,
        session: InspectorSessionId,
        opaque_override: bool,
        frame: Option<FrameId>,
    ) -> Result<(), InspectorError> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| {
            Self::inspector_error(InspectorErrorCode::Unavailable, "No secure random source")
        })?;
        let token = GrantToken(bytes);
        let scope = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (document, principal, scope) =
                state.evaluation_scope_for_frame(opaque_override, frame)?;
            state
                .inspector
                .as_mut()
                .ok_or_else(|| {
                    Self::inspector_error(InspectorErrorCode::Unavailable, "No inspector")
                })?
                .install_mutation_grant(session, document, token, principal, scope.clone())?;
            scope
        };
        let sent = self.inspector_send(
            session,
            InspectorCommand::GrantMutation,
            InspectorArgs::Grant {
                token,
                opaque_override: scope.opaque_override,
                origin: scope.origin,
            },
            true,
            frame,
        );
        if sent.is_err()
            && let Some(sessions) = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .inspector
                .as_mut()
        {
            sessions.clear_mutation_grant();
        }
        sent
    }

    /// Browser-UI only. Withdraw editing authority (browser record first, then the engine's).
    pub fn inspector_revoke_mutation(&self, session: InspectorSessionId) {
        if let Some(sessions) = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .inspector
            .as_mut()
        {
            sessions.clear_mutation_grant();
        }
        let _ = self.inspector_request(session, InspectorCommand::RevokeMutation);
    }

    /// Browser-UI only. Apply one edit. The browser attaches the mutation grant it holds for
    /// *this* session, document and principal; with none there is nothing to send.
    pub fn inspector_mutate(
        &self,
        session: InspectorSessionId,
        node: inspector::dom::InspectorNodeId,
        epoch: u64,
        op: inspector::edit::MutationOp,
    ) -> Result<(), InspectorError> {
        self.inspector_mutate_for_frame(session, node, epoch, op, None)
    }

    pub fn inspector_mutate_for_frame(
        &self,
        session: InspectorSessionId,
        node: inspector::dom::InspectorNodeId,
        epoch: u64,
        op: inspector::edit::MutationOp,
        frame: Option<FrameId>,
    ) -> Result<(), InspectorError> {
        let token = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .mutation_token_for_frame(session, frame);
        let Some(grant) = token else {
            return Err(Self::inspector_error(
                InspectorErrorCode::Unauthorized,
                "Editing is not enabled for this document",
            ));
        };
        self.inspector_send(
            session,
            InspectorCommand::Mutate,
            InspectorArgs::Mutate {
                grant,
                node,
                epoch,
                op,
            },
            true,
            frame,
        )
    }

    /// The generic UI entry. Commands that mint or carry authority are refused here: they have
    /// dedicated entry points that attach the browser's own record.
    pub(crate) fn inspector_request_args(
        &self,
        session: InspectorSessionId,
        command: InspectorCommand,
        args: InspectorArgs,
    ) -> Result<(), InspectorError> {
        self.inspector_send(session, command, args, false, None)
    }

    pub(crate) fn inspector_request_args_for_frame(
        &self,
        session: InspectorSessionId,
        command: InspectorCommand,
        args: InspectorArgs,
        frame: Option<FrameId>,
    ) -> Result<(), InspectorError> {
        self.inspector_send(session, command, args, false, frame)
    }

    fn inspector_send(
        &self,
        session: InspectorSessionId,
        command: InspectorCommand,
        args: InspectorArgs,
        privileged: bool,
        frame: Option<FrameId>,
    ) -> Result<(), InspectorError> {
        if !privileged
            && matches!(
                command,
                InspectorCommand::Mutate | InspectorCommand::GrantMutation
            )
        {
            return Err(Self::inspector_error(
                InspectorErrorCode::Unauthorized,
                "This command needs its dedicated entry point",
            ));
        }
        let (packet, context, expired) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let expired = state.expire_requests();
            if !state.lifecycle.accepts_requests() {
                return Err(Self::inspector_error(
                    InspectorErrorCode::Unavailable,
                    "Content worker is stopped",
                ));
            }
            let target = {
                let sessions = state.inspector.as_ref().ok_or_else(|| {
                    Self::inspector_error(InspectorErrorCode::Unavailable, "No inspector")
                })?;
                let mut target = sessions.registry().target();
                if let Some(f) = frame {
                    target.frame = f;
                }
                sessions.registry().authorize(session, target)?;
                target
            };
            InspectorRequest {
                version: inspector::INSPECTOR_VERSION,
                session,
                target,
                command,
                args: args.clone(),
            }
            .validate()?;
            if let InspectorArgs::DomNode { node }
            | InspectorArgs::DomChildren { node, .. }
            | InspectorArgs::Mutate { node, .. } = &args
            {
                if node.document
                    != (DocumentContext {
                        document: state.requests.document(),
                        revision: state.requests.revision(),
                    })
                {
                    return Err(Self::inspector_error(
                        InspectorErrorCode::StaleDocument,
                        "DOM node belongs to an old document",
                    ));
                }
            }
            if let InspectorArgs::Style { query } = &args {
                let current = DocumentContext {
                    document: state.requests.document(),
                    revision: state.requests.revision(),
                };
                if query.node().is_some_and(|n| n.document != current)
                    || query
                        .reference()
                        .is_some_and(|r| r.scope.document != current)
                {
                    return Err(Self::inspector_error(
                        InspectorErrorCode::StaleDocument,
                        "Style reference belongs to a replaced document",
                    ));
                }
                if query
                    .reference()
                    .is_some_and(|r| r.scope.target != target || r.scope.session != session)
                {
                    return Err(Self::inspector_error(
                        InspectorErrorCode::Unauthorized,
                        "Style reference belongs to another inspector",
                    ));
                }
            }
            let context = state
                .requests
                .begin_inspector(
                    session,
                    command,
                    std::time::Duration::from_millis(command.timeout_ms()),
                )
                .map_err(|error| InspectorError::from(&error))?;
            (
                Request::Inspector {
                    context,
                    request: InspectorPayload::new(&InspectorRequest {
                        version: inspector::INSPECTOR_VERSION,
                        session,
                        target,
                        command,
                        args,
                    }),
                },
                context,
                expired,
            )
        };
        self.cancel_queued(expired);
        let sent = self
            .requests
            .as_ref()
            .ok_or_else(|| {
                Self::inspector_error(InspectorErrorCode::Unavailable, "Worker is closed")
            })?
            .try_send(packet);
        if sent.is_err() {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(request) = state.requests.take(context) {
                state.request_failed(
                    request,
                    ProtocolError::new(ErrorCode::ResourceLimit, "Worker command was not queued"),
                );
            }
            return Err(Self::inspector_error(
                InspectorErrorCode::Busy,
                "Wega engine is busy or stopped",
            ));
        }
        Ok(())
    }

    /// Browser-UI only. Revokes first (every later reply or event for the id is dropped),
    /// cancels its pending requests, then tells the engine. Idempotent.
    pub fn inspector_close(&self, session: InspectorSessionId) {
        let cancelled = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let revoked = state
                .inspector
                .as_mut()
                .is_some_and(|sessions| sessions.revoke(session));
            if !revoked {
                return;
            }
            state
                .requests
                .cancel_inspector(session)
                .into_iter()
                .map(|request| request.context)
                .collect::<Vec<_>>()
        };
        self.cancel_queued(cancelled);
        if let Some(sender) = &self.requests {
            let _ = sender.try_send(Request::InspectorDetach { session });
        }
    }

    /// Drain what arrived for `session`. Expires timed-out requests first, so a hung engine
    /// yields `Timeout` here even though nothing else is being sent.
    pub(crate) fn inspector_poll(&self, session: InspectorSessionId) -> InspectorPoll {
        let (poll, expired) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let expired = state.expire_requests();
            let document = DocumentContext {
                document: state.requests.document(),
                revision: state.requests.revision(),
            };
            let closed = !state.lifecycle.accepts_requests()
                || state
                    .inspector
                    .as_ref()
                    .is_none_or(|sessions| sessions.registry().is_closed());
            let (results, events, console, grant, mutation) = state.inspector.as_mut().map_or_else(
                || (Vec::new(), Vec::new(), Vec::new(), None, None),
                |sessions| {
                    (
                        sessions.take_results(session),
                        sessions.take_events(session),
                        sessions.take_console(session),
                        sessions.grant_state(session),
                        sessions.mutation_state(session),
                    )
                },
            );
            (
                InspectorPoll {
                    document,
                    closed,
                    results,
                    events,
                    console,
                    grant,
                    mutation,
                },
                expired,
            )
        };
        self.cancel_queued(expired);
        poll
    }

    pub fn send(&self, request: Request) -> Result<(), String> {
        let (request, scoped, expired) = match request {
            Request::Evaluate(source) => {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let expired = state.expire_requests();
                if !state.lifecycle.accepts_requests() {
                    return Err("Content worker is stopped".into());
                }
                let context = state
                    .requests
                    .begin(
                        RequestKind::Evaluate,
                        std::time::Duration::from_millis(protocol::EVALUATION_TIMEOUT_MS),
                    )
                    .map_err(|error| error.message)?;
                state.interacted = true;
                state.evaluated = None;
                (
                    Request::EvaluateDocument { context, source },
                    Some(context),
                    expired,
                )
            }
            Request::CheckPageState(browser_request) => {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let expired = state.expire_requests();
                if !state.lifecycle.accepts_requests() {
                    return Err("Content worker is stopped".into());
                }
                let context = state
                    .requests
                    .begin(
                        RequestKind::PageState(browser_request),
                        std::time::Duration::from_millis(protocol::PAGE_STATE_TIMEOUT_MS),
                    )
                    .map_err(|error| error.message)?;
                (Request::CheckDocumentState(context), Some(context), expired)
            }
            request => (request, None, Vec::new()),
        };
        self.cancel_queued(expired);
        let activates = matches!(&request, Request::Click { .. })
            || matches!(&request, Request::Pointer { kind, .. } if kind == "down")
            || matches!(&request, Request::Key { pressed: true, repeat: false, key, .. } if !matches!(key.as_str(), "Escape" | "Shift" | "Control" | "Alt" | "Meta" | "Unidentified"));
        if activates {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let context = DocumentContext {
                document: state.requests.document(),
                revision: state.requests.revision(),
            };
            if state.lifecycle.accepts_content()
                && let Some(authority) = &mut state.authority
                && let Some(activation) = authority.activate(context, std::time::Instant::now())
                && !self.requests.as_ref().is_some_and(|sender| {
                    sender
                        .try_send(Request::Activate {
                            context,
                            activation,
                        })
                        .is_ok()
                })
            {
                authority.clear_activation();
                return Err("Worker could not accept trusted input activation".into());
            }
        }
        if matches!(
            &request,
            Request::Click { .. } | Request::Key { pressed: true, .. } | Request::Ime { .. }
        ) || matches!(&request, Request::Pointer { kind, .. } if kind == "down")
        {
            self.state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .interacted = true;
        }
        if let Request::Policy {
            offline,
            blocked_hosts,
            allowed_hosts,
            ..
        } = &request
        {
            self.broker.set_policy(wega_network::Policy {
                offline: *offline,
                blocked_hosts: blocked_hosts.clone(),
                allowed_hosts: allowed_hosts.clone(),
                allow_loopback: test_loopback_allowed(),
                ..Default::default()
            });
        }
        let result = self
            .requests
            .as_ref()
            .ok_or("Worker is closed")?
            .try_send(request)
            .map_err(|_| "Wega engine is busy or stopped. Reload the page.".to_string());
        if result.is_err()
            && activates
            && let Some(authority) = &mut self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .authority
        {
            authority.clear_activation();
        }
        if result.is_err()
            && let Some(context) = scoped
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(request) = state.requests.take(context) {
                state.request_failed(
                    request,
                    ProtocolError::new(ErrorCode::Cancelled, "Worker command was not queued"),
                );
            }
        }
        result
    }
    pub fn keyboard(
        &self,
        event: &winit::event::KeyEvent,
        modifiers: winit::keyboard::ModifiersState,
    ) -> Result<(), String> {
        let key = match &event.logical_key {
            winit::keyboard::Key::Character(value) => value.to_string(),
            winit::keyboard::Key::Named(value) => format!("{value:?}"),
            _ => "Unidentified".into(),
        };
        let code = match event.physical_key {
            winit::keyboard::PhysicalKey::Code(code) => format!("{code:?}"),
            _ => "Unidentified".into(),
        };
        let flags = u8::from(modifiers.shift_key())
            | u8::from(modifiers.control_key()) << 1
            | u8::from(modifiers.alt_key()) << 2
            | u8::from(modifiers.super_key()) << 3;
        self.send(Request::Key {
            key,
            code,
            text: event.text.as_ref().map(ToString::to_string),
            pressed: event.state.is_pressed(),
            modifiers: flags,
            repeat: event.repeat,
        })
    }
    pub fn ime(&self, event: &winit::event::Ime) -> Result<(), String> {
        match event {
            winit::event::Ime::Preedit(text, cursor) => self.send(Request::Ime {
                text: text.clone(),
                preedit: true,
                cursor: *cursor,
            }),
            winit::event::Ime::Commit(text) => self.send(Request::Ime {
                text: text.clone(),
                preedit: false,
                cursor: None,
            }),
            _ => Ok(()),
        }
    }
    pub fn command_sender(&self) -> Option<mpsc::SyncSender<Request>> {
        self.requests.clone()
    }
    pub fn url(&self) -> String {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .url
            .clone()
    }
    pub fn title(&self) -> String {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .title
            .clone()
    }
    pub fn loading(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .lifecycle
            .loading()
    }
    fn document_history(&self) -> (bool, bool) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (state.document_back, state.document_forward)
    }
    pub fn can_back(&self) -> bool {
        self.index > 0 || self.document_history().0
    }
    pub fn can_forward(&self) -> bool {
        self.index + 1 < self.history.len() || self.document_history().1
    }
    pub fn history_target(&self, forward: bool) -> Option<&str> {
        if forward {
            if self.index + 1 < self.history.len() {
                self.history.get(self.index + 1).map(String::as_str)
            } else {
                None
            }
        } else {
            if self.index > 0 {
                self.history.get(self.index - 1).map(String::as_str)
            } else {
                None
            }
        }
    }
    /// Pointer input in viewport CSS pixels; see `Command::Pointer`.
    /// `buttons` is (DOM `button`, DOM `buttons`).
    pub fn enable_accessibility(&self, enable: bool) {
        if let Ok(mut state) = self.state.lock() {
            if state.accessibility_enabled == enable {
                return;
            }
            state.accessibility_enabled = enable;
        }
        let _ = self.send(Request::EnableAccessibility(enable));
    }
    pub fn accessibility_action(&self, action: &str, target: u64, data: Option<&str>) {
        let _ = self.send(Request::AccessibilityAction {
            action: action.to_string(),
            target,
            data: data.map(str::to_string),
        });
    }
    pub fn select_files(&self, id: u64, paths: Vec<String>) {
        let _ = self.send(Request::FileSelected { id, paths });
    }
    #[allow(dead_code)]
    pub fn copy(&self) {
        let _ = self.send(Request::Copy);
    }
    #[allow(dead_code)]
    pub fn cut(&self) {
        let _ = self.send(Request::Cut);
    }
    #[allow(dead_code)]
    pub fn paste(&self, text: String) {
        let _ = self.send(Request::Paste(text));
    }
    #[allow(dead_code)]
    pub fn select_all(&self) {
        let _ = self.send(Request::SelectAll);
    }
    pub fn find_in_page(&self, query: String, backwards: bool, case_sensitive: bool) {
        let _ = self.send(Request::FindInPage {
            query,
            backwards,
            case_sensitive,
        });
    }
    #[allow(dead_code)]
    pub fn evaluate(&self, source: &str) {
        let _ = self.send(Request::Evaluate(source.to_string()));
    }
    pub fn pointer(
        &self,
        kind: &str,
        (x, y): (f32, f32),
        (button, buttons): (u8, u8),
        modifiers: u8,
        delta: (f64, f64),
    ) {
        let _ = self.send(Request::Pointer {
            kind: kind.into(),
            x,
            y,
            button,
            buttons,
            modifiers,
            delta_x: delta.0,
            delta_y: delta.1,
        });
    }
    /// Answer the open dialog (None cancels).
    pub fn answer_dialog(&mut self, context: DocumentContext, id: DialogId, value: Option<String>) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !state.accepts_context(context)
            || !state.dialog.as_ref().is_some_and(|dialog| {
                dialog.context == context
                    && dialog.id == id
                    && state
                        .authority
                        .as_ref()
                        .and_then(|authority| authority.resolve(context))
                        .as_ref()
                        == Some(&dialog.requester)
            })
        {
            return;
        }
        if self
            .send(Request::AnswerDialog { context, id, value })
            .is_err()
        {
            return;
        }
        state.dialog = None;
        self.dialog_input.clear();
        self.dialog_input_for = None;
    }
    pub fn freeze(&mut self, frozen: bool) {
        if self.send(Request::Freeze(frozen)).is_err() {
            return;
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.lifecycle.freeze(frozen);
        if frozen {
            if let Some(authority) = &mut state.authority {
                authority.clear_activation();
            }
            self.texture = None;
            state.frame = None;
            state.last_frame = None;
        }
        self.viewport = None;
    }
    pub fn resident_bytes(&self) -> Option<u64> {
        self._budget.resident_bytes()
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    fn request_load_opt(
        &self,
        url: &url::Url,
        bypass_cache: bool,
        form: Option<(u64, bool)>,
    ) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !state.lifecycle.accepts_requests() {
            return Err("Content worker is stopped".into());
        }
        let document = state
            .requests
            .next_document()
            .map_err(|error| error.message)?;
        self.send(match form {
            Some((form, resubmit)) => Request::LoadForm {
                url: url.to_string(),
                serial: document.0,
                form,
                resubmit,
            },
            None => Request::Load {
                url: url.to_string(),
                serial: document.0,
                bypass_cache,
            },
        })?;
        state.lifecycle.navigate();
        state.form_document = None;
        if let Some(authority) = &mut state.authority {
            authority.invalidate();
        }
        state.native.clear();
        state.dialog = None;
        state.cursor = None;
        state.evaluated = None;
        state.frame = None;
        state.last_frame = None;
        for request in state
            .requests
            .navigate(document)
            .map_err(|error| error.message)?
        {
            self.send_cancellations(
                state
                    .capabilities
                    .contains(&protocol::Capability::QueuedCancellation),
                [request.context],
            );
            state.request_failed(
                request,
                ProtocolError::new(ErrorCode::StaleDocument, "Document navigated"),
            );
        }
        state.interacted = false;
        state.compatibility = None;
        state.fallback_reported = false;
        drop(state);
        Ok(())
    }
    fn request_load(&self, url: &url::Url) -> Result<(), String> {
        self.request_load_opt(url, false, None)
    }
    pub fn reload_bypass_cache(&mut self) -> Result<(), String> {
        if let Ok(url) = url::Url::parse(&self.url()) {
            self.request_load_opt(&url, true, None)?;
        }
        Ok(())
    }
    pub fn clear_history(&mut self) {
        let current = self.url();
        self.history.clear();
        if !current.is_empty() {
            self.history.push(current);
        }
        self.index = 0;
        let _ = self.send(Request::ClearHistory);
    }
    pub fn load_url(&mut self, url: url::Url) -> Result<(), String> {
        self.request_load(&url)?;
        self.record_load(url);
        Ok(())
    }
    /// Approve a POST form the page announced with `ContentEvent::SubmitForm`.
    pub fn load_form(&mut self, url: url::Url, form: u64) -> Result<(), String> {
        self.request_load_opt(&url, false, Some((form, false)))?;
        self.record_load(url);
        Ok(())
    }
    /// Reloading this page would send a POST form again; ask the user first.
    pub fn reload_resubmits(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .form_document
            .is_some()
    }
    /// Send the form behind the current document again. Not a new history entry.
    pub fn resubmit(&mut self) -> Result<(), String> {
        let form = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .form_document
            .clone();
        let Some((url, form)) = form else {
            return Err("This form submission is no longer available".into());
        };
        self.request_load_opt(&url, false, Some((form, true)))
    }
    fn record_load(&mut self, url: url::Url) {
        self.history.truncate(self.index + 1);
        self.history.push(url.to_string());
        self.index = self.history.len() - 1;
        if self.history.len() > 256 {
            self.history.remove(0);
            self.index -= 1;
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.url = url.to_string();
        state.lifecycle.observe_loading(true);
    }
    pub fn resize(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        dark: bool,
    ) -> Result<(), String> {
        let viewport = (width, height, scale, self.zoom, dark);
        if self.viewport != Some(viewport) {
            self.send(Request::Resize {
                width,
                height,
                scale,
                zoom: self.zoom,
                dark,
            })?;
            self.viewport = Some(viewport);
        }
        Ok(())
    }
}
impl NavigationPort for Page {
    fn load(&mut self, url: url::Url) {
        let _ = self.load_url(url);
    }
    fn reload(&mut self) {
        if let Ok(url) = url::Url::parse(&self.url()) {
            let _ = self.request_load(&url);
        }
    }
    fn reload_bypass_cache(&mut self) {
        let _ = self.reload_bypass_cache();
    }
    fn clear_history(&mut self) {
        self.clear_history();
    }
    fn traverse(&mut self, forward: bool) -> bool {
        // The page's own entries first; it reports TraverseUnhandled otherwise.
        let (back, ahead) = self.document_history();
        if (forward && ahead) || (!forward && back) {
            return self
                .send(Request::Traverse(if forward { 1 } else { -1 }))
                .is_ok();
        }
        if (forward && self.index + 1 >= self.history.len()) || (!forward && self.index == 0) {
            return false;
        }
        let next = if forward {
            self.index + 1
        } else {
            self.index - 1
        };
        if url::Url::parse(&self.history[next])
            .map_err(|e| e.to_string())
            .and_then(|url| self.request_load(&url))
            .is_err()
        {
            return false;
        }
        self.index = next;
        true
    }
    fn zoom(&self) -> f32 {
        self.zoom
    }
    fn set_zoom(&mut self, value: f32) {
        self.zoom = value;
        self.viewport = None;
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.broker.revoke();
        let graceful = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.lifecycle.close();
            if let Some(authority) = &mut state.authority {
                authority.invalidate();
            }
            state.cancel_requests(ProtocolError::new(
                ErrorCode::Cancelled,
                "Content session is closing",
            ));
            state.native.clear();
            state.dialog = None;
            state
                .capabilities
                .contains(&protocol::Capability::GracefulShutdown)
        };
        if graceful
            && self
                .requests
                .as_ref()
                .is_some_and(|sender| sender.try_send(Request::Shutdown).is_ok())
        {
            self.child
                .allow_graceful_shutdown(wega_platform::process::MAX_SHUTDOWN_GRACE);
        }
        self.requests.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn harness_replies_cannot_consume_an_evaluation_or_complete_after_expiry() {
        let (mut state, _) = committed_state();
        let evaluation = state
            .requests
            .begin(RequestKind::Evaluate, std::time::Duration::from_secs(5))
            .unwrap();
        assert!(
            state
                .complete_harness(
                    evaluation,
                    RequestKind::Capture,
                    Event::DocumentCaptured {
                        context: evaluation,
                        width: 1,
                        height: 1,
                        hash: "0".repeat(64)
                    }
                )
                .is_err()
        );
        assert!(state.evaluations.back().unwrap().1.is_err());
        let capture = state
            .requests
            .begin(RequestKind::Capture, std::time::Duration::ZERO)
            .unwrap();
        state
            .complete_harness(
                capture,
                RequestKind::Capture,
                Event::DocumentCaptured {
                    context: capture,
                    width: 1,
                    height: 1,
                    hash: "0".repeat(64),
                },
            )
            .unwrap();
        assert!(matches!(
            &state.harness_results.back().unwrap().1,
            Err(ProtocolError {
                code: ErrorCode::Timeout,
                ..
            })
        ));
        assert!(state.requests.take(capture).is_none());
    }

    #[test]
    fn native_actions_cannot_transfer_to_a_restarted_worker_with_the_same_document_counters() {
        let (mut old, context) = committed_state();
        old.content_event(
            context,
            ContentEvent::Navigate("https://example.test".into()),
        );
        let (requester, _) = old.take_native_events(true).pop().unwrap();
        let (mut replacement, replacement_context) = committed_state();
        assert_eq!(context, replacement_context);
        let mut session = requester.session;
        session.process = ProcessSessionId([8; 16]);
        let mut authority = FrameAuthority::new(session);
        authority.bind(context, requester.principal.clone());
        replacement.authority = Some(authority);
        assert!(replacement.accepts_context(context));
        assert!(!replacement.accepts_requester(&requester));
    }

    #[test]
    fn popup_authority_cannot_be_forged_replayed_or_renewed_by_evaluation() {
        use protocol::identity::ActivationId;
        let (mut state, context) = committed_state();
        let popup = |activation| ContentEvent::ActivatedOpenWindow {
            url: "https://example.test".into(),
            activation,
        };
        state.content_event(
            context,
            ContentEvent::OpenWindow("https://example.test".into()),
        );
        state.content_event(context, popup(ActivationId(1)));
        assert!(state.take_native_events(true).is_empty());
        let now = std::time::Instant::now();
        let token = state
            .authority
            .as_mut()
            .unwrap()
            .activate(context, now)
            .unwrap();
        state.content_event(context, popup(token));
        state.content_event(context, popup(token));
        assert_eq!(state.take_native_events(true).len(), 1);
        state.content_event(context, popup(token));
        assert!(state.take_native_events(true).is_empty());
        let token = state
            .authority
            .as_mut()
            .unwrap()
            .activate(context, now - std::time::Duration::from_secs(6))
            .unwrap();
        state.content_event(context, popup(token));
        assert!(state.take_native_events(true).is_empty());
        let token = state
            .authority
            .as_mut()
            .unwrap()
            .activate(context, now)
            .unwrap();
        let request = state
            .requests
            .begin(RequestKind::Evaluate, std::time::Duration::from_secs(5))
            .unwrap();
        state.evaluation_result(request, Ok("true".into()));
        state.content_event(context, popup(token));
        assert_eq!(state.take_native_events(true).len(), 1);
        state.evaluation_result(request, Ok("true".into()));
        state.content_event(context, popup(token));
        assert!(state.take_native_events(true).is_empty());
    }

    fn committed_state() -> (Snapshot, DocumentContext) {
        let mut state = Snapshot {
            authority: Some(FrameAuthority::new(SessionIdentity {
                tab: TabId(7),
                frame: FrameId(1),
                process: ProcessSessionId([7; 16]),
                service: None,
            })),
            ..Default::default()
        };
        state
            .bind_document(0, protocol::DocumentRevision(1))
            .unwrap();
        state.lifecycle.observe_loading(false);
        (
            state,
            DocumentContext {
                document: protocol::DocumentId(0),
                revision: protocol::DocumentRevision(1),
            },
        )
    }

    fn inspected_state() -> (Snapshot, DocumentContext, InspectorSessionId) {
        let (mut state, context) = committed_state();
        let target = state
            .authority
            .as_ref()
            .map(|a| TargetId::of(&a.session()))
            .unwrap();
        state.inspector = Some(HostSessions::new(target));
        let (session, _) = state
            .inspector
            .as_mut()
            .unwrap()
            .open(&SessionIssuer::new())
            .unwrap();
        (state, context, session)
    }
    fn begin(state: &mut Snapshot, session: InspectorSessionId, ms: u64) -> RequestContext {
        state
            .requests
            .begin_inspector(
                session,
                InspectorCommand::GetTargetInfo,
                std::time::Duration::from_millis(ms),
            )
            .unwrap()
    }
    fn info(state: &Snapshot, context: DocumentContext) -> inspector::InspectorResponse {
        inspector::InspectorResponse::TargetInfo(inspector::TargetInfo {
            target: state.inspector.as_ref().unwrap().registry().target(),
            document: context,
            protocol_version: protocol::VERSION,
            inspector_version: inspector::INSPECTOR_VERSION,
            engine: "test".into(),
        })
    }
    fn drain(state: &mut Snapshot, session: InspectorSessionId) -> Vec<Completed> {
        state.inspector.as_mut().unwrap().take_results(session)
    }

    #[test]
    fn inspector_replies_complete_once_and_only_for_the_issuing_session_and_context() {
        let (mut state, doc, session) = inspected_state();
        let context = begin(&mut state, session, 5_000);
        // A reply naming another session consumes the request but delivers nothing.
        let other = InspectorSessionId(session.0 + 1);
        let reply = info(&state, doc);
        state.inspector_response(context, other, Ok(reply.clone()));
        let refused = drain(&mut state, session);
        assert_eq!(
            refused.len(),
            1,
            "the issuing request fails, it does not hang"
        );
        assert_eq!(
            refused[0].result.as_ref().unwrap_err().code,
            InspectorErrorCode::InvalidPayload,
            "no data from a mismatched reply is delivered"
        );
        assert_eq!(state.requests.inspector_pending(), 0);
        // A real reply, once.
        let context = begin(&mut state, session, 5_000);
        state.inspector_response(context, session, Ok(reply.clone()));
        state.inspector_response(context, session, Ok(reply.clone()));
        let results = drain(&mut state, session);
        assert_eq!(results.len(), 1, "a duplicate reply must not deliver twice");
        assert_eq!(results[0].session, session);
        // A reply for a request that was never issued is ignored.
        let forged = RequestContext {
            request: protocol::RequestId(9_999),
            ..context
        };
        state.inspector_response(forged, session, Ok(reply));
        assert!(drain(&mut state, session).is_empty());
    }

    #[test]
    fn a_reply_that_matches_another_request_kind_is_refused_without_killing_the_page() {
        let (mut state, doc, session) = inspected_state();
        let evaluation = state
            .requests
            .begin(RequestKind::Evaluate, std::time::Duration::from_secs(5))
            .unwrap();
        let reply = info(&state, doc);
        state.inspector_response(evaluation, session, Ok(reply));
        assert!(drain(&mut state, session).is_empty());
        assert!(state.evaluations.back().unwrap().1.is_err());
        assert!(state.lifecycle.accepts_requests());
    }

    #[test]
    fn a_reply_arriving_after_detach_is_dropped() {
        let (mut state, doc, session) = inspected_state();
        let context = begin(&mut state, session, 5_000);
        state.inspector.as_mut().unwrap().revoke(session);
        let reply = info(&state, doc);
        state.inspector_response(context, session, Ok(reply));
        assert!(drain(&mut state, session).is_empty());
        assert_eq!(state.inspector.as_ref().unwrap().queued(), (0, 0));
    }

    #[test]
    fn navigation_turns_pending_inspector_requests_into_stale_document_errors() {
        let (mut state, doc, session) = inspected_state();
        let context = begin(&mut state, session, 5_000);
        state
            .bind_document(0, protocol::DocumentRevision(doc.revision.0 + 1))
            .unwrap();
        let results = drain(&mut state, session);
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].result.as_ref().unwrap_err().code,
            InspectorErrorCode::StaleDocument
        );
        // The engine's late answer for the old document is ignored.
        let reply = info(&state, doc);
        state.inspector_response(context, session, Ok(reply));
        assert!(drain(&mut state, session).is_empty());
    }

    #[test]
    fn an_unanswered_inspector_request_times_out_without_any_further_send() {
        let (mut state, _, session) = inspected_state();
        begin(&mut state, session, 0);
        let expired = state.expire_requests();
        assert_eq!(expired.len(), 1);
        let results = drain(&mut state, session);
        assert_eq!(
            results[0].result.as_ref().unwrap_err().code,
            InspectorErrorCode::Timeout
        );
        assert_eq!(state.requests.inspector_pending(), 0);
    }

    #[test]
    fn a_reply_after_its_deadline_is_reported_as_a_timeout_not_data() {
        let (mut state, doc, session) = inspected_state();
        let context = begin(&mut state, session, 0);
        let reply = info(&state, doc);
        state.inspector_response(context, session, Ok(reply));
        let results = drain(&mut state, session);
        assert_eq!(
            results[0].result.as_ref().unwrap_err().code,
            InspectorErrorCode::Timeout
        );
    }

    #[test]
    fn pending_inspector_requests_are_capped_below_the_shared_limit() {
        let (mut state, _, session) = inspected_state();
        for _ in 0..inspector::MAX_INSPECTOR_PENDING {
            begin(&mut state, session, 5_000);
        }
        assert!(
            state
                .requests
                .begin_inspector(
                    session,
                    InspectorCommand::GetTargetInfo,
                    std::time::Duration::from_secs(1)
                )
                .is_err()
        );
        assert!(
            state
                .requests
                .begin(RequestKind::Evaluate, std::time::Duration::from_secs(1))
                .is_ok()
        );
    }

    #[test]
    fn inspector_events_need_the_current_document_stamp_and_a_subscription() {
        let (mut state, doc, session) = inspected_state();
        let loading = InspectorEvent::LoadingChanged { loading: true };
        state.inspector_event(doc, session, 1, loading.clone());
        assert_eq!(
            state.inspector.as_ref().unwrap().queued().0,
            0,
            "not subscribed"
        );
        let context = begin(&mut state, session, 5_000);
        let _ = context;
        state.inspector.as_mut().unwrap().complete(
            session,
            InspectorCommand::SubscribeStatus,
            Ok(inspector::InspectorResponse::Subscribed),
        );
        state.inspector_event(doc, session, 1, loading.clone());
        let stale = DocumentContext {
            revision: protocol::DocumentRevision(doc.revision.0 + 5),
            ..doc
        };
        state.inspector_event(stale, session, 2, loading.clone());
        assert_eq!(
            state.inspector.as_ref().unwrap().queued().0,
            1,
            "stale stamp dropped"
        );
        state.inspector_event(doc, session, 1, loading.clone());
        assert_eq!(
            state.inspector.as_ref().unwrap().queued().0,
            1,
            "replayed seq dropped"
        );
        // A flood from a hostile or buggy engine stays within the ring.
        for seq in 3..10_000 {
            state.inspector_event(doc, session, seq, loading.clone());
        }
        assert!(state.inspector.as_ref().unwrap().queued().0 <= inspector::EVENT_RING);
    }

    fn principal_of(origin: protocol::authority::Origin) -> Principal {
        Principal {
            origin,
            top_level_site: None,
        }
    }
    fn tuple_principal() -> Principal {
        principal_of(protocol::authority::Origin::Tuple(
            "https://page.test".into(),
        ))
    }
    /// A committed document bound to `principal`, with a live inspector session.
    fn inspected_with(principal: Principal) -> (Snapshot, DocumentContext, InspectorSessionId) {
        let (mut state, _) = committed_state();
        let target = state
            .authority
            .as_ref()
            .map(|a| TargetId::of(&a.session()))
            .unwrap();
        state.inspector = Some(HostSessions::new(target));
        let revision = protocol::DocumentRevision(5);
        state.bind_principal(0, revision, principal).unwrap();
        let doc = DocumentContext {
            document: protocol::DocumentId(0),
            revision,
        };
        // The browser has one issuer for every tab, so ids never collide across pages.
        let (session, _) = state
            .inspector
            .as_mut()
            .unwrap()
            .open(SessionIssuer::shared())
            .unwrap();
        (state, doc, session)
    }
    fn grant_in(
        state: &mut Snapshot,
        session: InspectorSessionId,
        token: GrantToken,
        opaque_override: bool,
    ) -> Result<policy::GrantScope, InspectorError> {
        let (document, principal, scope) = state.evaluation_scope(opaque_override)?;
        state.inspector.as_mut().unwrap().install_grant(
            session,
            document,
            token,
            principal,
            scope.clone(),
        )?;
        Ok(scope)
    }

    #[test]
    fn the_grant_decision_follows_the_committed_principal() {
        // A tuple principal: allowed, scoped to the principal's own origin, no override stored.
        let (mut state, _, session) = inspected_with(tuple_principal());
        let scope = grant_in(&mut state, session, GrantToken([1; 16]), true).unwrap();
        assert_eq!(scope.origin.as_deref(), Some("https://page.test"));
        assert!(!scope.opaque_override);
        // An opaque principal (file:, data:, about:, an uncorroborated commit): refused without
        // the user's explicit override, allowed with it.
        let (mut state, _, session) =
            inspected_with(principal_of(protocol::authority::Origin::Opaque));
        let refused = grant_in(&mut state, session, GrantToken([2; 16]), false).unwrap_err();
        assert_eq!(refused.code, InspectorErrorCode::PolicyDenied);
        assert!(
            state.evaluation_token(session).is_none(),
            "a refused grant stores nothing"
        );
        let scope = grant_in(&mut state, session, GrantToken([2; 16]), true).unwrap();
        assert_eq!((scope.origin, scope.opaque_override), (None, true));
        assert_eq!(state.evaluation_token(session), Some(GrantToken([2; 16])));
    }

    #[test]
    fn a_document_without_an_established_principal_can_never_be_granted_evaluation() {
        // Not bound at all (authority missing), replaced (navigation advanced the stamp), and
        // not yet committed: all refuse, with and without the override.
        let (mut state, _, session) = inspected_with(tuple_principal());
        state.authority = None;
        for flag in [false, true] {
            assert_eq!(
                grant_in(&mut state, session, GrantToken([3; 16]), flag)
                    .unwrap_err()
                    .code,
                InspectorErrorCode::PolicyDenied
            );
        }
        let (mut state, _, session) = inspected_with(tuple_principal());
        let next = state.requests.next_document().unwrap();
        state.requests.navigate(next).unwrap(); // stamp advanced, no principal bound yet
        assert!(state.current_principal().is_none());
        for flag in [false, true] {
            assert_eq!(
                grant_in(&mut state, session, GrantToken([3; 16]), flag)
                    .unwrap_err()
                    .code,
                InspectorErrorCode::PolicyDenied
            );
        }
        let (mut state, _, session) = inspected_with(tuple_principal());
        state.lifecycle.crash();
        assert!(grant_in(&mut state, session, GrantToken([3; 16]), true).is_err());
    }

    #[test]
    fn a_grant_is_dead_the_moment_the_principal_changes_even_for_the_same_document_stamp() {
        let (mut state, doc, session) = inspected_with(tuple_principal());
        let token = GrantToken([4; 16]);
        grant_in(&mut state, session, token, false).unwrap();
        assert_eq!(state.evaluation_token(session), Some(token));
        // The authority re-binds the *same* document context to another principal.
        let other = principal_of(protocol::authority::Origin::Tuple(
            "https://other.test".into(),
        ));
        state.authority.as_mut().unwrap().bind(doc, other);
        assert_eq!(
            state.evaluation_token(session),
            None,
            "stale principal/document combination"
        );
        // And to opaque, and back to the original: the original grant is still bound to it.
        state
            .authority
            .as_mut()
            .unwrap()
            .bind(doc, principal_of(protocol::authority::Origin::Opaque));
        assert_eq!(state.evaluation_token(session), None);
        state
            .authority
            .as_mut()
            .unwrap()
            .bind(doc, tuple_principal());
        assert_eq!(state.evaluation_token(session), Some(token));
        // A forged principal cannot be injected from the engine side: the only way in is
        // `FrameAuthority::bind`, which the browser calls with a broker-observed principal.
        assert!(
            state
                .authority
                .as_ref()
                .unwrap()
                .resolve(DocumentContext {
                    revision: protocol::DocumentRevision(doc.revision.0 + 1),
                    ..doc
                })
                .is_none()
        );
    }

    #[test]
    fn grants_of_two_tabs_never_unlock_each_other() {
        let (mut a, doc_a, session_a) = inspected_with(tuple_principal());
        let (mut b, doc_b, session_b) = inspected_with(tuple_principal());
        assert_eq!(
            doc_a, doc_b,
            "identical counters in both tabs: only the registry separates them"
        );
        grant_in(&mut a, session_a, GrantToken([5; 16]), false).unwrap();
        assert!(a.evaluation_token(session_a).is_some());
        assert!(
            b.evaluation_token(session_b).is_none(),
            "B was never granted"
        );
        assert!(
            b.evaluation_token(session_a).is_none(),
            "A's session id means nothing in B"
        );
        assert!(
            a.evaluation_token(session_b).is_none(),
            "B's session id means nothing in A"
        );
        // Even installing A's identifiers into B is refused: A's session is not live there.
        let (document, principal, scope) = b.evaluation_scope(false).unwrap();
        assert!(
            b.inspector
                .as_mut()
                .unwrap()
                .install_grant(session_a, document, GrantToken([5; 16]), principal, scope)
                .is_err()
        );
    }

    #[test]
    fn an_evaluation_grant_is_cleared_when_the_navigation_commits() {
        let (mut state, doc, session) = inspected_with(tuple_principal());
        let token = GrantToken([0x42; 16]);
        grant_in(&mut state, session, token, false).unwrap();
        assert_eq!(state.evaluation_token(session), Some(token));
        let next = DocumentContext {
            revision: protocol::DocumentRevision(doc.revision.0 + 1),
            ..doc
        };
        // The next document commits with the same principal: the grant still does not carry over.
        state
            .bind_principal(0, next.revision, tuple_principal())
            .unwrap();
        assert_eq!(state.evaluation_token(session), None);
        let sessions = state.inspector.as_ref().unwrap();
        assert_eq!(sessions.grant_for(session, doc, &tuple_principal()), None);
        assert_eq!(
            sessions.grant_for(session, next, &tuple_principal()),
            None,
            "not carried to the new document"
        );
        assert_eq!(sessions.grant_state(session), None);
    }

    #[test]
    fn console_events_need_an_enabled_console_and_the_current_stamp_and_stay_bounded() {
        use protocol::inspector::{ConsoleLevel, ConsoleMessage};
        let (mut state, doc, session) = inspected_state();
        let message = |seq: u64| {
            InspectorEvent::ConsoleMessageAdded(Box::new(ConsoleMessage {
                seq,
                timestamp_ms: 1,
                level: ConsoleLevel::Log,
                method: "log".into(),
                args: vec![],
                text: "x".repeat(1000),
                source: None,
                exception: None,
            }))
        };
        state.inspector_event(doc, session, 1, message(1));
        assert_eq!(
            state.inspector.as_ref().unwrap().console_queued().0,
            0,
            "console not enabled"
        );
        state.inspector.as_mut().unwrap().complete(
            session,
            InspectorCommand::EnableConsole,
            Ok(inspector::InspectorResponse::ConsoleEnabled {
                retained: 0,
                first_seq: 1,
            }),
        );
        state.inspector_event(doc, session, 2, message(2));
        let stale = DocumentContext {
            revision: protocol::DocumentRevision(doc.revision.0 + 3),
            ..doc
        };
        state.inspector_event(stale, session, 3, message(3));
        assert_eq!(
            state.inspector.as_ref().unwrap().console_queued().0,
            1,
            "stale stamp dropped"
        );
        for seq in 4..50_000u64 {
            state.inspector_event(doc, session, seq, message(seq));
        }
        let (entries, bytes) = state.inspector.as_ref().unwrap().console_queued();
        assert!(
            entries <= inspector::CONSOLE_QUEUE_ENTRIES && bytes <= inspector::CONSOLE_QUEUE_BYTES
        );
        let drained = state.inspector.as_mut().unwrap().take_console(session);
        assert!(matches!(
            drained[0],
            InspectorEvent::ConsoleMessagesDropped { .. }
        ));
    }

    #[test]
    fn the_grant_token_never_reaches_a_debug_rendering_of_the_wire_command() {
        let request = InspectorRequest {
            version: inspector::INSPECTOR_VERSION,
            session: InspectorSessionId(1),
            target: TargetId::of(&SessionIdentity {
                tab: TabId(1),
                frame: FrameId(1),
                process: ProcessSessionId([1; 16]),
                service: None,
            }),
            command: InspectorCommand::Evaluate,
            args: InspectorArgs::Evaluate {
                expression: "1".into(),
                grant: GrantToken([0xC3; 16]),
            },
        };
        let command = Request::Inspector {
            context: RequestContext {
                document: protocol::DocumentId(0),
                revision: protocol::DocumentRevision(0),
                request: protocol::RequestId(1),
            },
            request: InspectorPayload::new(&request),
        };
        let rendered = format!("{command:?} {request:?}");
        assert!(
            !rendered.contains("195") && !rendered.to_lowercase().contains("c3"),
            "{rendered}"
        );
    }

    #[test]
    fn a_dead_process_never_authorises_an_inspector_session_again() {
        let (mut state, doc, session) = inspected_state();
        begin(&mut state, session, 5_000);
        state.lifecycle.crash();
        state.close_inspector();
        let sessions = state.inspector.as_mut().unwrap();
        assert!(sessions.registry().is_closed());
        assert!(sessions.open(&SessionIssuer::new()).is_err());
        assert!(
            sessions
                .registry()
                .authorize(session, sessions.registry().target())
                .is_err()
        );
        let reply = info(&state, doc);
        state.inspector_response(
            RequestContext {
                document: doc.document,
                revision: doc.revision,
                request: protocol::RequestId(1),
            },
            session,
            Ok(reply),
        );
        assert!(drain(&mut state, session).is_empty());
    }

    #[test]
    fn buffered_actions_cannot_escape_a_replacement_document_or_pending_navigation() {
        let (mut state, context) = committed_state();
        state.content_event(
            context,
            ContentEvent::OpenWindow("https://old.example/".into()),
        );
        state.content_event(
            context,
            ContentEvent::Download {
                url: "https://old.example/file".into(),
                cookies: "private".into(),
            },
        );
        state
            .bind_document(0, protocol::DocumentRevision(2))
            .unwrap();
        assert!(state.take_native_events(true).is_empty());
        assert!(!state.accepts_context(context));
        let current = DocumentContext {
            revision: protocol::DocumentRevision(2),
            ..context
        };
        state.content_event(
            current,
            ContentEvent::Navigate("https://new.example/".into()),
        );
        state.lifecycle.navigate();
        assert!(state.take_native_events(true).is_empty());
        assert!(!state.lifecycle.presents_frames());
    }

    #[test]
    fn a_duplicate_commit_does_not_close_an_inline_dialog_and_a_late_close_cannot_close_its_successor()
     {
        let (mut state, context) = committed_state();
        let dialog = |id| ContentEvent::Dialog {
            id: DialogId(id),
            kind: "confirm".into(),
            message: "Question".into(),
            default: String::new(),
        };
        assert!(state.content_event(context, dialog(1)).is_none());
        state.bind_document(0, context.revision).unwrap();
        assert_eq!(state.dialog.as_ref().unwrap().id, DialogId(1));
        assert!(state.content_event(context, dialog(1)).is_none());
        state.content_event(context, ContentEvent::DialogClosed(DialogId(1)));
        state.content_event(context, dialog(2));
        state.content_event(context, ContentEvent::DialogClosed(DialogId(1)));
        assert_eq!(state.dialog.as_ref().unwrap().id, DialogId(2));
        assert_eq!(
            state.content_event(context, dialog(1)),
            Some((context, DialogId(1)))
        );
        state.lifecycle.navigate();
        assert_eq!(
            state.content_event(context, dialog(3)),
            Some((context, DialogId(3)))
        );
    }

    #[test]
    fn screenshots_retain_the_last_frame_after_ui_upload_but_not_after_navigation() {
        let (state, context) = committed_state();
        let shared = Mutex::new(state);
        accept_frame(
            &shared,
            context.document.0,
            context.revision,
            1,
            1,
            vec![20, 30, 40, 255],
        );
        let mut state = shared.lock().unwrap();
        assert!(state.frame.take().is_some());
        assert_eq!(&*state.last_frame.as_ref().unwrap().2, &[20, 30, 40, 255]);
        state
            .bind_document(
                context.document.0,
                protocol::DocumentRevision(context.revision.0 + 1),
            )
            .unwrap();
        assert!(state.frame.is_none() && state.last_frame.is_none());
    }

    #[test]
    fn native_permission_responses_are_document_bound_and_grants_expire_on_commit() {
        use protocol::permissions::PermissionFeature;
        use wega::permissions::PermissionPort;
        let (state, context) = committed_state();
        let requester = state.authority.as_ref().unwrap().resolve(context).unwrap();
        let shared = Arc::new(Mutex::new(state));
        let (sender, receive) = mpsc::sync_channel(4);
        let permission = |id| crate::permission_adapter::Permission {
            sender: sender.clone(),
            state: shared.clone(),
            requester: requester.clone(),
            id,
            feature: PermissionFeature::Notifications,
        };
        permission(1).respond(true);
        assert!(matches!(
            receive.try_recv().unwrap(),
            Request::AnswerPermission { id: 1, allow: true }
        ));
        assert!(
            shared
                .lock()
                .unwrap()
                .grants
                .contains(&PermissionFeature::Notifications)
        );
        {
            let mut state = shared.lock().unwrap();
            let next = protocol::DocumentRevision(context.revision.0 + 1);
            let document = state.requests.document().0;
            state.bind_document(document, next).unwrap();
            assert!(state.grants.is_empty());
        }
        permission(2).respond(true);
        assert!(
            receive.try_recv().is_err(),
            "An old prompt cannot grant a replacement document"
        );
    }

    #[test]
    fn background_actions_remain_bounded_and_wait_for_their_own_tab() {
        let (mut state, context) = committed_state();
        let activation = state
            .authority
            .as_mut()
            .unwrap()
            .activate(context, std::time::Instant::now())
            .unwrap();
        state.content_event(
            context,
            ContentEvent::ActivatedOpenWindow {
                url: "https://example.org/".into(),
                activation,
            },
        );
        state.content_event(
            context,
            ContentEvent::Download {
                url: "https://example.org/file".into(),
                cookies: String::new(),
            },
        );
        let background = state.take_native_events(false);
        assert_eq!(background.len(), 1);
        assert!(matches!(&background[0].1, ContentEvent::Download { .. }));
        for _ in 0..100 {
            state.content_event(
                context,
                ContentEvent::Navigate("https://example.org/".into()),
            );
        }
        assert_eq!(state.native.len(), 32);
        assert!(matches!(
            &state.take_native_events(true)[0].1,
            ContentEvent::ActivatedOpenWindow { .. }
        ));
    }

    #[test]
    fn a_clean_reply_buffered_before_navigation_cannot_authorize_closing_the_new_document() {
        let mut state = Snapshot::default();
        let context = state
            .requests
            .begin(RequestKind::PageState(7), std::time::Duration::from_secs(2))
            .unwrap();
        state.requests.take(context).unwrap();
        state.page_checks.push((context, 7, false));
        state
            .requests
            .navigate(state.requests.next_document().unwrap())
            .unwrap();
        assert_eq!(state.take_page_checks(), vec![(7, true)]);
        assert!(state.take_page_checks().is_empty());
    }

    #[test]
    fn a_clean_reply_from_an_old_dom_is_stale_even_without_a_browser_navigation() {
        let mut state = Snapshot::default();
        state
            .requests
            .commit(protocol::DocumentRevision(1))
            .unwrap();
        let context = state
            .requests
            .begin(
                RequestKind::PageState(10),
                std::time::Duration::from_secs(2),
            )
            .unwrap();
        state.requests.take(context).unwrap();
        state.page_checks.push((context, 10, false));
        state
            .requests
            .commit(protocol::DocumentRevision(2))
            .unwrap();
        assert_eq!(state.take_page_checks(), vec![(10, true)]);
    }

    #[test]
    fn timeout_and_worker_exit_require_confirmation_and_resolve_evaluations() {
        let mut state = Snapshot::default();
        state
            .requests
            .begin(RequestKind::PageState(8), std::time::Duration::ZERO)
            .unwrap();
        state.expire_requests();
        assert_eq!(state.take_page_checks(), vec![(8, true)]);
        state
            .requests
            .begin(RequestKind::PageState(9), std::time::Duration::from_secs(2))
            .unwrap();
        let evaluation = state
            .requests
            .begin(RequestKind::Evaluate, std::time::Duration::from_secs(5))
            .unwrap();
        state.cancel_requests(ProtocolError::new(ErrorCode::Cancelled, "Worker stopped"));
        assert_eq!(state.take_page_checks(), vec![(9, true)]);
        let (context, result) = state.evaluations.pop_front().unwrap();
        assert_eq!(context, evaluation);
        assert_eq!(result.unwrap_err().code, ErrorCode::Cancelled);
        assert!(state.requests.take(evaluation).is_none());
    }
}
