use crate::cookies::Cookies;
use std::{
    io::Read,
    sync::{Arc, Mutex, mpsc},
};
use url::Url;

pub use wega_network::Policy as NetworkPolicy;
#[derive(Clone)]
pub(crate) enum Client {
    Local {
        http: wega_network::LocalClient,
        policy: Arc<std::sync::RwLock<NetworkPolicy>>,
        cookies: Arc<wega_network::Cookies>,
    },
    Remote(wega_network::Remote),
}
impl Client {
    pub fn response(
        &self,
        request: &wega_network::Request,
    ) -> Result<wega_network::Response, String> {
        match self {
            Self::Local {
                http,
                policy,
                cookies,
            } => http.fetch(request, policy, cookies),
            Self::Remote(remote) => remote.fetch(request),
        }
    }
    pub fn detach_frame(&self, frame: u64) {
        if let Self::Remote(remote) = self {
            let _ = remote.detach_frame(frame);
        }
    }
}

/// What a request is for; documents are top-level navigations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Destination {
    Document,
    /// A nested browsing context's document: a navigation, but never top-level (cookies use
    /// the cross-site context and mixed content applies).
    Frame,
    Module,
    Script,
    Style,
    Image,
    Font,
    #[default]
    Other,
}

/// Everything about a request besides its URL.
#[derive(Clone, Debug)]
pub(crate) struct FetchContext {
    pub method: reqwest::Method,
    pub body: Option<Vec<u8>>,
    pub content_type: Option<String>,
    /// The document that made the request; None for navigations the user started.
    pub initiator: Option<Url>,
    pub referrer_policy: Option<String>,
    pub destination: Destination,
    pub bypass_cache: bool,
    /// Service worker scripts are never served by a service worker.
    pub bypass_service_worker: bool,
    /// Never send or store cookies and other ambient credentials (opaque-origin documents).
    pub omit_credentials: bool,
    pub frame: Option<u64>,
    pub parent_frame: Option<u64>,
    pub resource_csp: Option<std::sync::Arc<std::sync::RwLock<crate::csp::Csp>>>,
}
impl Default for FetchContext {
    fn default() -> Self {
        Self {
            method: reqwest::Method::GET,
            body: None,
            content_type: None,
            initiator: None,
            referrer_policy: None,
            destination: Destination::Other,
            bypass_cache: false,
            bypass_service_worker: false,
            omit_credentials: false,
            frame: None,
            parent_frame: None,
            resource_csp: None,
        }
    }
}
impl FetchContext {
    pub fn subresource(initiator: &Url, destination: Destination) -> Self {
        Self {
            initiator: Some(initiator.clone()),
            destination,
            ..Default::default()
        }
    }
}

pub(crate) struct Response {
    pub url: Url,
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub bytes: Vec<u8>,
    /// The final request was still a POST, i.e. no redirect turned it into a GET.
    pub posted: bool,
}
impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
    fn local(url: Url, bytes: Vec<u8>, content_type: Option<&str>) -> Self {
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(value) = content_type.and_then(|t| t.parse().ok()) {
            headers.insert(reqwest::header::CONTENT_TYPE, value);
        }
        Self {
            url,
            status: 200,
            headers,
            bytes,
            posted: false,
        }
    }
}

/// Mixed content: a secure document never loads insecure subresources. Top-level
/// navigations may still move from https to http.
pub(crate) fn mixed_content(initiator: Option<&Url>, url: &Url, top_level: bool) -> bool {
    !top_level
        && initiator.is_some_and(|i| matches!(i.scheme(), "https" | "wss"))
        && matches!(url.scheme(), "http" | "ws")
        && !is_loopback(url)
}
fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(host)) => host == "localhost" || host.ends_with(".localhost"),
        None => false,
    }
}

/// The Referer value for a request, per Referrer-Policy (default
/// strict-origin-when-cross-origin).
pub(crate) fn referrer(initiator: &Url, target: &Url, policy: Option<&str>) -> Option<String> {
    if !matches!(initiator.scheme(), "http" | "https") {
        return None;
    }
    let mut full = initiator.clone();
    full.set_fragment(None);
    let _ = full.set_username("");
    let _ = full.set_password(None);
    let origin = format!("{}/", initiator.origin().ascii_serialization());
    let same_origin = initiator.origin() == target.origin();
    let downgrade = initiator.scheme() == "https" && target.scheme() == "http";
    let policy = policy
        .and_then(|p| p.split(',').map(str::trim).rfind(|p| !p.is_empty()))
        .unwrap_or("strict-origin-when-cross-origin")
        .to_ascii_lowercase();
    match policy.as_str() {
        "no-referrer" => None,
        "no-referrer-when-downgrade" => (!downgrade).then(|| full.to_string()),
        "origin" => Some(origin),
        "origin-when-cross-origin" => Some(if same_origin {
            full.to_string()
        } else {
            origin
        }),
        "same-origin" => same_origin.then(|| full.to_string()),
        "strict-origin" => (!downgrade).then_some(origin),
        "unsafe-url" => Some(full.to_string()),
        _ if same_origin => Some(full.to_string()),
        _ => (!downgrade).then_some(origin),
    }
}

type Task = Box<dyn FnOnce(&Client) + Send>;
/// Offers a request to something that may answer it before the network does
/// (service workers). Implemented by the worker layer; `Network` does not depend on it.
pub(crate) trait FetchInterceptor: Send + Sync {
    /// `None` means the request continues to the network.
    fn intercept(
        &self,
        network: &Network,
        client: Option<&Url>,
        request: &wega_network::Request,
    ) -> Option<Result<wega_network::Response, String>>;
}
#[derive(Clone)]
pub(crate) struct Network {
    jobs: mpsc::SyncSender<Task>,
    pub policy: Arc<std::sync::RwLock<NetworkPolicy>>,
    pub wake: Arc<dyn Fn() + Send + Sync>,
    pub cookies: Arc<Cookies>,
    pub storage_dir: Option<std::path::PathBuf>,
    pub remote: Option<wega_network::Remote>,
    pub fonts: Option<Arc<Vec<Vec<u8>>>>,
    /// Offers requests to service workers; wired by the engine (see `workers::Hubs`).
    interceptor: Arc<std::sync::OnceLock<Arc<dyn FetchInterceptor>>>,
    /// Cache API stores for documents and workers when no broker owns them.
    cache_stores: Arc<Mutex<std::collections::HashMap<String, wega_network::CacheStorage>>>,
    /// When the current document was created; a service worker activated
    /// later controls it only after `clients.claim()`.
    navigated: Arc<Mutex<std::time::Instant>>,
    client: Client,
    /// The iframe this handle makes requests for.
    pub frame: Option<u64>,
    detached: Arc<std::sync::atomic::AtomicUsize>,
}
impl Network {
    pub(crate) fn set_interceptor(&self, interceptor: Arc<dyn FetchInterceptor>) {
        let _ = self.interceptor.set(interceptor);
    }
    fn intercept(
        &self,
        client: Option<&Url>,
        request: &wega_network::Request,
    ) -> Option<Result<wega_network::Response, String>> {
        self.interceptor.get()?.intercept(self, client, request)
    }
    pub fn new(policy: NetworkPolicy, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Self, String> {
        Self::create(policy, wake, None)
    }
    pub fn brokered(
        policy: NetworkPolicy,
        wake: Arc<dyn Fn() + Send + Sync>,
        remote: wega_network::Remote,
    ) -> Result<Self, String> {
        Self::create(policy, wake, Some(remote))
    }
    fn create(
        policy: NetworkPolicy,
        wake: Arc<dyn Fn() + Send + Sync>,
        remote: Option<wega_network::Remote>,
    ) -> Result<Self, String> {
        let policy = Arc::new(std::sync::RwLock::new(policy));
        let brokered = remote.is_some();
        let broker = remote.clone();
        let fonts = remote
            .as_ref()
            .filter(|remote| remote.is_bound())
            .map(|remote| {
                ["sans-serif", "serif", "monospace"]
                    .into_iter()
                    .map(|generic| {
                        remote.resource(
                            wega_network::ResourceRequest::Font {
                                generic: generic.into(),
                            },
                            &[],
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(Arc::new)
            })
            .transpose()?;
        let (client, cookies) = if let Some(remote) = remote {
            (
                Client::Remote(remote.clone()),
                Arc::new(crate::cookies::Cookies::Remote(remote)),
            )
        } else {
            let cookies = Arc::new(wega_network::Cookies::default());
            (
                Client::Local {
                    http: wega_network::LocalClient::new()?,
                    policy: policy.clone(),
                    cookies: cookies.clone(),
                },
                Arc::new(crate::cookies::Cookies::Local(cookies)),
            )
        };
        let detached_client = client.clone();
        let (jobs, receiver) = mpsc::sync_channel::<Task>(32);
        let receiver = Arc::new(Mutex::new(receiver));
        // Tab workers keep two bounded broker dispatchers so independent resources
        // can complete out of order. They own no HTTP/TLS clients.
        // The standalone library retains a bounded local pool for in-process users.
        for index in 0..if brokered { 2 } else { 4 } {
            let receiver = receiver.clone();
            let client = client.clone();
            std::thread::Builder::new()
                .name(format!("wega-net-{index}"))
                .spawn(move || {
                    loop {
                        let Ok(job) = receiver
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .recv()
                        else {
                            break;
                        };
                        job(&client);
                    }
                })
                .map_err(|error| error.to_string())?;
        }
        Ok(Self {
            jobs,
            policy,
            wake,
            storage_dir: None,
            remote: broker,
            fonts,
            cookies,
            interceptor: Default::default(),
            cache_stores: Default::default(),
            navigated: Arc::new(Mutex::new(std::time::Instant::now())),
            client: detached_client,
            frame: None,
            detached: Default::default(),
        })
    }
    pub fn detach_frame(&self, frame: u64) {
        self.client.detach_frame(frame);
    }
    /// The same services, making requests for the document in iframe `frame`.
    pub fn for_frame(&self, frame: u64) -> Self {
        let mut network = self.clone();
        if let Some(remote) = &self.remote {
            let remote = remote.for_frame(Some(frame));
            network.client = Client::Remote(remote.clone());
            network.remote = Some(remote);
            network.frame = Some(frame);
        }
        network
    }
    pub fn spawn(&self, task: impl FnOnce(&Client) + Send + 'static) -> Result<(), String> {
        // Dispatchers are shared by the whole tab; the client says which document asks.
        let client = self.client.clone();
        self.jobs
            .try_send(Box::new(move |_| task(&client)))
            .map_err(|_| "Network queue is full".into())
    }
    /// Run a task on its own thread. Worker realms use this so their requests
    /// never wait behind document requests that are waiting on them.
    pub fn spawn_detached(
        &self,
        task: impl FnOnce(&Client) + Send + 'static,
    ) -> Result<(), String> {
        use std::sync::atomic::Ordering;
        if self.detached.fetch_add(1, Ordering::AcqRel) >= 16 {
            self.detached.fetch_sub(1, Ordering::AcqRel);
            return Err("Network queue is full".into());
        }
        let (client, counter) = (self.client.clone(), self.detached.clone());
        std::thread::Builder::new()
            .name("wega-net-worker".into())
            .spawn(move || {
                task(&client);
                counter.fetch_sub(1, Ordering::AcqRel);
            })
            .map(|_| ())
            .map_err(|error| {
                self.detached.fetch_sub(1, Ordering::AcqRel);
                error.to_string()
            })
    }
    /// A script-initiated request. `client` is the document the request is
    /// made for; its controlling service worker sees the request first.
    pub fn request(
        &self,
        request: wega_network::Request,
        client: Option<Url>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<wega_network::Response, String>>>>
    {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let network = self.clone();
        let detached = client.is_none();
        let task = move |http: &Client| {
            let result = network
                .intercept(client.as_ref(), &request)
                .unwrap_or_else(|| http.response(&request));
            let _ = sender.send(result);
        };
        let queued = if detached {
            self.spawn_detached(task)
        } else {
            self.spawn(task)
        };
        Box::pin(async move {
            queued?;
            receiver.await.map_err(|_| "Network dispatcher stopped")?
        })
    }
    pub fn navigated(&self) -> std::time::Instant {
        *self
            .navigated
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn mark_navigated(&self) {
        *self
            .navigated
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = std::time::Instant::now();
    }
    /// One Cache API operation for the origin of `url`.
    pub fn cache_call(&self, url: &Url, payload: &str) -> Result<serde_json::Value, String> {
        if !wega_network::cache_api::cache_allowed(url) {
            return Err("SecurityError: Cache storage requires a secure context".into());
        }
        if payload.len() > wega_network::MAX_BODY {
            return Err("QuotaExceededError: Cache operation exceeds IPC budget".into());
        }
        let operation: wega_network::cache_api::CacheOperation =
            serde_json::from_str(payload).map_err(|error| error.to_string())?;
        let origin = url.origin().ascii_serialization();
        if let Some(remote) = &self.remote {
            let bytes = remote.resource(
                wega_network::ResourceRequest::Cache { origin },
                payload.as_bytes(),
            )?;
            return serde_json::from_slice(&bytes).map_err(|error| error.to_string());
        }
        let mut stores = self
            .cache_stores
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !stores.contains_key(&origin) {
            let store = match &self.storage_dir {
                Some(root) => wega_network::CacheStorage::open_origin(root, &origin)?,
                None => wega_network::CacheStorage::in_memory()?,
            };
            stores.insert(origin.clone(), store);
        }
        stores
            .get_mut(&origin)
            .expect("store inserted above")
            .api_call(operation)
    }
    /// Offer a document or subresource load to the controlling service worker.
    fn service_worker_response(
        &self,
        url: &Url,
        context: &FetchContext,
        limit: usize,
    ) -> Option<Result<Response, String>> {
        if context.bypass_service_worker {
            return None;
        }
        let mut request = wega_network::Request::get(url, limit);
        request.method = context.method.to_string();
        request.body = context.body.clone().unwrap_or_default();
        request.initiator = context.initiator.clone();
        request.top_level = context.destination == Destination::Document;
        request.destination = match context.destination {
            Destination::Document | Destination::Frame => {
                wega_network::ResourceDestination::Document
            }
            Destination::Module => wega_network::ResourceDestination::Module,
            Destination::Script => wega_network::ResourceDestination::Script,
            Destination::Style => wega_network::ResourceDestination::Style,
            Destination::Image => wega_network::ResourceDestination::Image,
            Destination::Font => wega_network::ResourceDestination::Font,
            Destination::Other => wega_network::ResourceDestination::Subresource,
        };
        if let Some(kind) = &context.content_type {
            request.headers.push(("content-type".into(), kind.clone()));
        }
        let answer = self.intercept(context.initiator.as_ref(), &request)?;
        Some(answer.and_then(|response| {
            let mut headers = reqwest::header::HeaderMap::new();
            for (name, value) in response.headers {
                if let (Ok(name), Ok(value)) =
                    (name.parse::<reqwest::header::HeaderName>(), value.parse())
                {
                    headers.append(name, value);
                }
            }
            if response.body.len() > limit {
                return Err("Resource exceeds the size limit".into());
            }
            if !(200..300).contains(&response.status) && !request.top_level {
                return Err(format!("HTTP status {}", response.status));
            }
            Ok(Response {
                url: Url::parse(&response.url).unwrap_or_else(|_| url.clone()),
                status: response.status,
                headers,
                bytes: response.body,
                posted: context.method == reqwest::Method::POST,
            })
        }))
    }
    fn policy(&self) -> NetworkPolicy {
        self.policy
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    pub fn fetch(
        &self,
        client: &Client,
        url: &Url,
        context: &FetchContext,
        limit: usize,
        local_base: Option<&std::path::Path>,
    ) -> Result<Response, String> {
        match url.scheme() {
            "http" | "https" => self.fetch_http(client, url, context, limit),
            "file" => {
                if let Client::Remote(remote) = client {
                    let bytes = remote.resource(
                        wega_network::ResourceRequest::File {
                            url: url.to_string(),
                            limit,
                        },
                        &[],
                    )?;
                    let html = url.path().ends_with(".html") || url.path().ends_with(".htm");
                    return Ok(Response::local(
                        url.clone(),
                        bytes,
                        html.then_some("text/html"),
                    ));
                }

                let path = url
                    .to_file_path()
                    .map_err(|_| "Invalid file address")?
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
                if local_base.is_none_or(|base| !path.starts_with(base)) {
                    return Err("Local file request is outside this document's directory".into());
                }
                let mut bytes = Vec::new();
                std::fs::File::open(&path)
                    .map_err(|e| e.to_string())?
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                if bytes.len() > limit {
                    return Err("Resource exceeds the size limit".into());
                }
                let html = path.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")
                });
                Ok(Response::local(
                    url.clone(),
                    bytes,
                    html.then_some("text/html"),
                ))
            }
            "data" => {
                if url.as_str().len() > limit.saturating_mul(2) {
                    return Err("Data resource exceeds the size limit".into());
                }
                let parsed = data_url::DataUrl::process(url.as_str())
                    .map_err(|_| "Invalid data resource")?;
                let mime = parsed.mime_type().to_string();
                let data = parsed
                    .decode_to_vec()
                    .map_err(|_| "Invalid data encoding")?
                    .0;
                if data.len() > limit {
                    return Err("Resource exceeds the size limit".into());
                }
                Ok(Response::local(url.clone(), data, Some(&mime)))
            }
            _ => Err("Unsupported address scheme".into()),
        }
    }
    fn fetch_http(
        &self,
        client: &Client,
        url: &Url,
        context: &FetchContext,
        limit: usize,
    ) -> Result<Response, String> {
        if let Some(answer) = self.service_worker_response(url, context, limit) {
            return answer;
        }
        let top_level = context.destination == Destination::Document;
        let mut url = url.clone();
        let mut method = context.method.clone();
        let mut body = context.body.clone();
        let mut content_type = context.content_type.clone();
        for _hop in 0..=8 {
            if let (Some(csp), Some(document)) = (&context.resource_csp, &context.initiator) {
                let directive = match context.destination {
                    Destination::Style => Some("style-src-elem"),
                    Destination::Font => Some("font-src"),
                    Destination::Image => Some("img-src"),
                    _ => None,
                };
                if let Some(directive) = directive {
                    if !csp
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .allows_url(directive, &url, document, None)
                    {
                        return Err(format!(
                            "Content Security Policy blocks resource redirect: {url}"
                        ));
                    }
                }
            }
            if !self.policy().permits(&url) {
                return Err("Network request blocked by browsing policy".into());
            }
            if mixed_content(context.initiator.as_ref(), &url, top_level) {
                return Err(format!("Mixed content blocked: {url}"));
            }
            let mut request = if context.destination == Destination::Frame {
                let parent_url = context.initiator.as_ref().unwrap_or(&url);
                wega_network::Request::iframe(
                    &url,
                    parent_url,
                    context.frame.unwrap_or(2),
                    context.parent_frame,
                    limit,
                )
            } else {
                wega_network::Request::get(&url, limit)
            };
            request.method = method.to_string();
            request.body = body.clone().unwrap_or_default();
            request.initiator = context.initiator.clone();
            request.top_level = top_level;
            request.frame = context.frame;
            request.parent_frame = context.parent_frame;
            if context.destination != Destination::Frame {
                request.origin = context
                    .initiator
                    .as_ref()
                    .map(|url| url.origin().ascii_serialization())
                    .unwrap_or_else(|| "null".into());
            }
            request.destination = match context.destination {
                Destination::Document => wega_network::ResourceDestination::Document,
                Destination::Frame => wega_network::ResourceDestination::Iframe,
                Destination::Module => wega_network::ResourceDestination::Module,
                Destination::Script => wega_network::ResourceDestination::Script,
                Destination::Style => wega_network::ResourceDestination::Style,
                Destination::Image => wega_network::ResourceDestination::Image,
                Destination::Font => wega_network::ResourceDestination::Font,
                Destination::Other => wega_network::ResourceDestination::Subresource,
            };
            if matches!(context.destination, Destination::Module | Destination::Font) {
                request.mode = "cors".into();
                request.credentials = "same-origin".into();
            } else if !matches!(
                context.destination,
                Destination::Document | Destination::Frame
            ) {
                request.mode = "no-cors".into();
            }
            if context.omit_credentials {
                request.credentials = "omit".into();
            }
            request.redirect = "manual".into();
            if let Some(initiator) = &context.initiator
                && let Some(value) = referrer(initiator, &url, context.referrer_policy.as_deref())
            {
                request.headers.push(("referer".into(), value));
            }
            if let Some(kind) = &content_type {
                request.headers.push(("content-type".into(), kind.clone()));
            }
            if context.bypass_cache {
                request.cache = "reload".into();
                request
                    .headers
                    .push(("cache-control".into(), "no-cache".into()));
                request.headers.push(("pragma".into(), "no-cache".into()));
            }
            let response = client.response(&request)?;
            let status =
                reqwest::StatusCode::from_u16(response.status).map_err(|e| e.to_string())?;
            let mut headers = reqwest::header::HeaderMap::new();
            for (name, value) in response.headers {
                if let (Ok(name), Ok(value)) =
                    (name.parse::<reqwest::header::HeaderName>(), value.parse())
                {
                    headers.append(name, value);
                }
            }
            if status.is_redirection()
                && let Some(location) = headers
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
            {
                let next = url.join(location).map_err(|e| e.to_string())?;
                if status == reqwest::StatusCode::SEE_OTHER
                    || (matches!(status.as_u16(), 301 | 302) && method == reqwest::Method::POST)
                {
                    if method != reqwest::Method::HEAD {
                        method = reqwest::Method::GET;
                    }
                    body = None;
                    content_type = None;
                }
                url = next;
                continue;
            }
            if !status.is_success() && !top_level {
                return Err(format!("HTTP status {status}"));
            }
            let bytes = response.body;
            return Ok(Response {
                url,
                status: status.as_u16(),
                headers,
                bytes,
                posted: method == reqwest::Method::POST,
            });
        }
        Err("Too many redirects".into())
    }
}

impl wega_adapter_v8::ScriptNetwork for Network {
    fn remote(&self) -> Option<wega_network::Remote> {
        self.remote.clone()
    }
    fn storage_dir(&self) -> Option<std::path::PathBuf> {
        self.storage_dir.clone()
    }
    fn queue(&self, task: Box<dyn FnOnce() + Send>) -> Result<(), String> {
        self.spawn(move |_| task())
    }
    fn fetch_module(
        &self,
        document: &Url,
        url: Url,
        limit: usize,
        local: Option<std::path::PathBuf>,
    ) -> wega_adapter_v8::BoxFuture<Result<(Url, Vec<u8>), String>> {
        let network = self.clone();
        let context = FetchContext::subresource(document, Destination::Module);
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let spawned = self.spawn(move |client| {
            let result = network
                .fetch(client, &url, &context, limit, local.as_deref())
                .map(|response| (response.url, response.bytes));
            let _ = sender.send(result);
        });
        Box::pin(async move {
            spawned?;
            receiver.await.map_err(|error| error.to_string())?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }
    #[test]
    fn referrer_defaults_to_strict_origin_when_cross_origin() {
        let page = url("https://a.example/path/page?q=1#frag");
        assert_eq!(
            referrer(&page, &url("https://a.example/x"), None).as_deref(),
            Some("https://a.example/path/page?q=1")
        );
        assert_eq!(
            referrer(&page, &url("https://b.example/x"), None).as_deref(),
            Some("https://a.example/")
        );
        assert_eq!(referrer(&page, &url("http://b.example/x"), None), None);
        assert_eq!(
            referrer(&page, &url("https://a.example/x"), Some("no-referrer")),
            None
        );
    }
    #[test]
    fn secure_documents_block_insecure_subresources_only() {
        let secure = url("https://a.example/");
        assert!(mixed_content(
            Some(&secure),
            &url("http://b.example/x.js"),
            false
        ));
        assert!(!mixed_content(
            Some(&secure),
            &url("http://b.example/"),
            true
        ));
        assert!(!mixed_content(
            Some(&secure),
            &url("http://127.0.0.1/x.js"),
            false
        ));
        assert!(!mixed_content(
            Some(&url("http://a.example/")),
            &url("http://b.example/"),
            false
        ));
    }
}
