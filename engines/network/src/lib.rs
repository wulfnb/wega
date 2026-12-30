//! Bounded HTTP/cache/cookie broker. Capabilities travel only over private worker IPC.
//! The loopback socket speaks a binary-framed protocol, never HTTP or WebSocket.
use serde::{Deserialize, Serialize};
mod connection;
mod cors;
mod services;
mod websocket;
use connection::Connection;
pub use services::{ResourceRequest, service_worker_store};
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use url::Url;
use websocket::resolve_target;
pub use wega_cookies::{CookieEntry, Cookies, SiteContext};
use wega_protocol::{
    authority::{Origin, Principal},
    identity::{PartitionId, ServiceIdentity, ServiceSessionId},
};
pub use wega_storage::{CacheEntry, CacheStorage, IndexedDB, cache_api, cache_storage, indexeddb};
const MAX_HEADER: usize = 64 * 1024;
pub const MAX_BODY: usize = 8 * 1024 * 1024;
const CACHE_BYTES: usize = 32 * 1024 * 1024;

fn is_private_or_loopback(host: &str) -> bool {
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        match ip {
            std::net::IpAddr::V4(v4) => {
                let octets = v4.octets();
                octets[0] == 127
                    || octets[0] == 10
                    || (octets[0] == 172 && (16..=31).contains(&octets[1]))
                    || (octets[0] == 192 && octets[1] == 168)
                    || (octets[0] == 169 && octets[1] == 254)
                    || octets[0] == 0
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
                    || v6
                        .to_ipv4_mapped()
                        .is_some_and(|ip| is_private_or_loopback(&ip.to_string()))
            }
        }
    } else {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ResourceDestination {
    #[default]
    Empty,
    Document,
    Iframe,
    Script,
    Style,
    Image,
    Font,
    Fetch,
    Xhr,
    WebSocket,
    Module,
    Subresource,
}

#[derive(Clone, Debug)]
pub struct HstsEntry {
    pub expires_at: Instant,
    pub include_subdomains: bool,
}

#[derive(Default)]
pub struct HstsPolicy {
    entries: HashMap<String, HstsEntry>,
}

impl HstsPolicy {
    pub fn update(&mut self, host: &str, header_val: &str) {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() || host.len() > 253 || header_val.len() > MAX_HEADER {
            return;
        }
        let mut max_age = None;
        let mut include_subdomains = false;
        for part in header_val.split(';') {
            let part = part.trim();
            if let Some(age_str) = part.strip_prefix("max-age=") {
                if let Ok(age) = age_str.trim().parse::<u64>() {
                    max_age = Some(age);
                }
            } else if part.eq_ignore_ascii_case("includesubdomains") {
                include_subdomains = true;
            }
        }
        if let Some(age) = max_age {
            if age == 0 {
                self.entries.remove(&host);
            } else {
                // Bound server-controlled state and duration arithmetic. A hostile
                // max-age must not panic and permanently remove a broker worker.
                let now = Instant::now();
                let Some(expires_at) =
                    now.checked_add(Duration::from_secs(age.min(365 * 24 * 60 * 60)))
                else {
                    return;
                };
                self.entries.retain(|_, entry| entry.expires_at > now);
                if self.entries.len() >= 4096
                    && !self.entries.contains_key(&host)
                    && let Some(oldest) = self
                        .entries
                        .iter()
                        .min_by_key(|(_, entry)| entry.expires_at)
                        .map(|(host, _)| host.clone())
                {
                    self.entries.remove(&oldest);
                }
                self.entries.insert(
                    host,
                    HstsEntry {
                        expires_at,
                        include_subdomains,
                    },
                );
            }
        }
    }

    pub fn should_upgrade(&mut self, host: &str) -> bool {
        let now = Instant::now();
        self.entries.retain(|_, entry| entry.expires_at > now);
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if let Some(entry) = self.entries.get(&host)
            && entry.expires_at > now
        {
            return true;
        }
        for (domain, entry) in &self.entries {
            if entry.include_subdomains
                && entry.expires_at > now
                && host.ends_with(&format!(".{domain}"))
            {
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Default, Debug)]
pub struct Policy {
    pub offline: bool,
    pub blocked_hosts: String,
    pub allowed_hosts: String,
    pub allow_loopback: bool,
    pub blocked_destinations: Vec<ResourceDestination>,
}
impl Policy {
    pub fn permits(&self, url: &Url) -> bool {
        if self.offline || !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        let host = url
            .host_str()
            .unwrap_or_default()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let matches = |rules: &str| {
            rules.split_whitespace().any(|rule| {
                let rule = rule
                    .trim_start_matches("*.")
                    .trim_end_matches('.')
                    .to_ascii_lowercase();
                !rule.is_empty() && (host == rule || host.ends_with(&format!(".{rule}")))
            })
        };
        !matches(&self.blocked_hosts)
            && (self.allowed_hosts.trim().is_empty() || matches(&self.allowed_hosts))
    }

    pub fn permits_request(&self, request: &Request, url: &Url) -> Result<(), String> {
        if !self.permits(url) {
            return Err("Network request blocked by browsing policy".into());
        }
        if self.blocked_destinations.contains(&request.destination)
            || (request.destination == ResourceDestination::Module
                && self
                    .blocked_destinations
                    .contains(&ResourceDestination::Script))
        {
            return Err(format!(
                "Resource destination {:?} blocked by policy",
                request.destination
            ));
        }
        let target_host = url.host_str().unwrap_or_default();
        if is_private_or_loopback(target_host) && !self.allow_loopback {
            let allowed_explicitly = self.allowed_hosts.split_whitespace().any(|rule| {
                let rule = rule
                    .trim_start_matches("*.")
                    .trim_end_matches('.')
                    .to_ascii_lowercase();
                !rule.is_empty()
                    && (target_host == rule || target_host.ends_with(&format!(".{rule}")))
            });
            if !allowed_explicitly {
                let initiator_is_private = request
                    .initiator
                    .as_ref()
                    .and_then(|i| i.host_str())
                    .map(is_private_or_loopback)
                    .unwrap_or(false);
                let origin_host = request
                    .origin
                    .trim_start_matches("http://")
                    .trim_start_matches("https://")
                    .split(':')
                    .next()
                    .unwrap_or("");
                let origin_is_private = is_private_or_loopback(origin_host);
                if !initiator_is_private
                    && !origin_is_private
                    && !request.origin.is_empty()
                    && request.origin != "null"
                {
                    return Err(format!(
                        "Private network target '{}' blocked by policy",
                        target_host
                    ));
                }
            }
        }
        // Mixed Content Level 2: Block active mixed content from HTTPS initiator
        let origin_is_https = request.origin.starts_with("https://")
            || request
                .initiator
                .as_ref()
                .is_some_and(|i| i.scheme() == "https");
        if origin_is_https && url.scheme() == "http" {
            let active = matches!(
                request.destination,
                ResourceDestination::Script
                    | ResourceDestination::Module
                    | ResourceDestination::Style
                    | ResourceDestination::Iframe
                    | ResourceDestination::Fetch
                    | ResourceDestination::Xhr
                    | ResourceDestination::WebSocket
            );
            if active {
                return Err(format!(
                    "Active mixed content blocked: {:?} request to '{}' from HTTPS initiator",
                    request.destination, url
                ));
            }
        }
        Ok(())
    }
}

pub fn compute_referrer(referrer_url: &Url, target_url: &Url, policy: &str) -> Option<String> {
    let policy = policy.trim().to_ascii_lowercase();
    let is_downgrade = referrer_url.scheme() == "https" && target_url.scheme() == "http";
    let is_same_origin = referrer_url.origin() == target_url.origin();
    let mut clean_url = referrer_url.clone();
    clean_url.set_fragment(None);
    let _ = clean_url.set_username("");
    let _ = clean_url.set_password(None);
    let clean_str = clean_url.to_string();
    let mut origin_str = referrer_url.origin().ascii_serialization();
    if !origin_str.ends_with('/') {
        origin_str.push('/');
    }

    match policy.as_str() {
        "no-referrer" => None,
        "no-referrer-when-downgrade" => {
            if is_downgrade {
                None
            } else {
                Some(clean_str)
            }
        }
        "same-origin" => {
            if is_same_origin {
                Some(clean_str)
            } else {
                None
            }
        }
        "origin" => Some(origin_str),
        "strict-origin" => {
            if is_downgrade {
                None
            } else {
                Some(origin_str)
            }
        }
        "origin-when-cross-origin" => {
            if is_same_origin {
                Some(clean_str)
            } else {
                Some(origin_str)
            }
        }
        "strict-origin-when-cross-origin" | "" => {
            if is_same_origin {
                Some(clean_str)
            } else if is_downgrade {
                None
            } else {
                Some(origin_str)
            }
        }
        "unsafe-url" => Some(clean_str),
        _ => {
            if is_same_origin {
                Some(clean_str)
            } else if is_downgrade {
                None
            } else {
                Some(origin_str)
            }
        }
    }
}

fn default_mode() -> String {
    "cors".into()
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Request {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    #[serde(skip)]
    pub body: Vec<u8>,
    pub origin: String,
    #[serde(default)]
    pub initiator: Option<Url>,
    #[serde(default)]
    pub top_level: bool,
    #[serde(default)]
    pub frame: Option<u64>,
    #[serde(default)]
    pub parent_frame: Option<u64>,
    /// The documents around the requesting one, as the broker knows them. Never taken from
    /// a worker: a request is same-site only when all of them are.
    #[serde(skip)]
    pub embedders: Vec<Url>,
    pub credentials: String,
    pub redirect: String,
    pub cache: String,
    #[serde(default)]
    pub destination: ResourceDestination,
    #[serde(default = "default_mode")]
    pub mode: String,
    pub limit: usize,
}
impl Request {
    fn site_context(&self, url: &Url, method: &str) -> SiteContext {
        if self
            .embedders
            .iter()
            .any(|page| !Cookies::same_site(url, page))
        {
            return SiteContext::CrossSite;
        }
        Cookies::context(
            url,
            self.initiator.as_ref(),
            self.top_level && matches!(method, "GET" | "HEAD"),
        )
    }
    pub fn get(url: &Url, limit: usize) -> Self {
        Self {
            url: url.to_string(),
            method: "GET".into(),
            headers: vec![],
            body: vec![],
            origin: url.origin().ascii_serialization(),
            initiator: None,
            top_level: true,
            frame: None,
            parent_frame: None,
            embedders: vec![],
            credentials: "include".into(),
            redirect: "follow".into(),
            cache: "default".into(),
            destination: ResourceDestination::Document,
            mode: "navigate".into(),
            limit,
        }
    }
    pub fn subresource(url: &Url, destination: ResourceDestination, limit: usize) -> Self {
        Self {
            url: url.to_string(),
            method: "GET".into(),
            headers: vec![],
            body: vec![],
            origin: url.origin().ascii_serialization(),
            initiator: Some(url.clone()),
            top_level: false,
            frame: None,
            parent_frame: None,
            embedders: vec![],
            credentials: "include".into(),
            redirect: "follow".into(),
            cache: "default".into(),
            destination,
            mode: "cors".into(),
            limit,
        }
    }
    pub fn iframe(
        url: &Url,
        parent_url: &Url,
        frame: u64,
        parent_frame: Option<u64>,
        limit: usize,
    ) -> Self {
        Self {
            url: url.to_string(),
            method: "GET".into(),
            headers: vec![],
            body: vec![],
            origin: parent_url.origin().ascii_serialization(),
            initiator: Some(parent_url.clone()),
            top_level: false,
            frame: Some(frame),
            parent_frame,
            embedders: vec![],
            credentials: "include".into(),
            redirect: "manual".into(),
            cache: "default".into(),
            destination: ResourceDestination::Iframe,
            mode: "navigate".into(),
            limit,
        }
    }
    fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.mode.as_str(),
            "cors" | "no-cors" | "same-origin" | "navigate"
        ) || self.limit == 0
            || self.limit > MAX_BODY
            || self.body.len() > MAX_BODY
            || self.headers.len() > 128
            || self
                .headers
                .iter()
                .map(|(name, value)| name.len() + value.len())
                .sum::<usize>()
                > MAX_HEADER / 2
            || self.origin.len() > 16 * 1024
            || self.url.len() > 16 * 1024
            || !matches!(
                self.method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
            )
        {
            return Err("Invalid or oversized network request".into());
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Response {
    pub url: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub redirected: bool,
    #[serde(skip)]
    pub body: Vec<u8>,
}
impl Response {
    pub fn status_text(&self) -> &'static str {
        reqwest::StatusCode::from_u16(self.status)
            .ok()
            .and_then(|status| status.canonical_reason())
            .unwrap_or("")
    }
}
fn cache_cost(key: &str, response: &Response) -> usize {
    key.len()
        + response.url.len()
        + response.body.len()
        + response
            .headers
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum::<usize>()
        + std::mem::size_of::<Entry>()
}
struct Entry {
    key: String,
    response: Response,
    until: Instant,
}
#[derive(Default)]
struct Cache {
    entries: VecDeque<Entry>,
    bytes: usize,
}
impl Cache {
    fn clear_scope(&mut self, scope: &str) {
        let prefix = format!("{scope}\n");
        self.entries.retain(|entry| !entry.key.starts_with(&prefix));
        self.bytes = self
            .entries
            .iter()
            .map(|entry| cache_cost(&entry.key, &entry.response))
            .sum();
    }
    fn get(&mut self, key: &str, limit: usize) -> Result<Option<Response>, String> {
        let now = Instant::now();
        self.entries.retain(|entry| entry.until > now);
        self.bytes = self
            .entries
            .iter()
            .map(|entry| cache_cost(&entry.key, &entry.response))
            .sum();
        let Some(index) = self.entries.iter().position(|entry| entry.key == key) else {
            return Ok(None);
        };
        let entry = self.entries.remove(index).unwrap();
        let result = if entry.response.body.len() > limit {
            Err("Response exceeds its size limit".into())
        } else {
            Ok(Some(entry.response.clone()))
        };
        self.entries.push_back(entry);
        result
    }
    fn insert(&mut self, key: String, response: &Response) {
        if response.status != 200
            || response.body.len() > 2 * 1024 * 1024
            || response.headers.iter().any(|(name, _)| {
                name.eq_ignore_ascii_case("set-cookie") || name.eq_ignore_ascii_case("vary")
            })
        {
            return;
        }
        let control = response
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("cache-control"))
            .map(|(_, value)| value.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(",");
        let tokens: Vec<_> = control.split(',').map(str::trim).collect();
        if !tokens.contains(&"public")
            || tokens
                .iter()
                .any(|value| matches!(*value, "no-cache" | "no-store" | "private"))
        {
            return;
        }
        let ttl = tokens
            .iter()
            .find_map(|token| token.strip_prefix("max-age=")?.parse::<u64>().ok())
            .unwrap_or(0)
            .min(300);
        if ttl == 0 {
            return;
        }
        let cost = cache_cost(&key, response);
        if cost > CACHE_BYTES {
            return;
        }
        if let Some(index) = self.entries.iter().position(|entry| entry.key == key) {
            let old = self.entries.remove(index).unwrap();
            self.bytes -= cache_cost(&old.key, &old.response);
        }
        while self.bytes + cost > CACHE_BYTES || self.entries.len() >= 128 {
            let Some(old) = self.entries.pop_front() else {
                break;
            };
            self.bytes -= cache_cost(&old.key, &old.response);
        }
        self.bytes += cost;
        self.entries.push_back(Entry {
            key,
            response: response.clone(),
            until: Instant::now() + Duration::from_secs(ttl),
        });
    }
}
#[derive(Clone)]
pub struct LocalClient(reqwest::blocking::Client);
impl LocalClient {
    pub fn new() -> Result<Self, String> {
        reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(2)
            .user_agent("Wega/0.1 (Native/V8)")
            .build()
            .map(Self)
            .map_err(|e| e.to_string())
    }
    pub fn fetch(
        &self,
        request: &Request,
        policy: &RwLock<Policy>,
        cookies: &Cookies,
    ) -> Result<Response, String> {
        self.fetch_cached(request, policy, cookies, None, None)
    }
    pub fn fetch_with_hsts(
        &self,
        request: &Request,
        policy: &RwLock<Policy>,
        cookies: &Cookies,
        hsts: Option<&Mutex<HstsPolicy>>,
    ) -> Result<Response, String> {
        self.fetch_cached(request, policy, cookies, None, hsts)
    }
    fn fetch_cached(
        &self,
        request: &Request,
        policy: &RwLock<Policy>,
        cookies: &Cookies,
        cache: Option<(&Mutex<Cache>, &str)>,
        hsts: Option<&Mutex<HstsPolicy>>,
    ) -> Result<Response, String> {
        request.validate()?;
        let mut url = Url::parse(&request.url).map_err(|e| e.to_string())?;
        if url.scheme() == "http"
            && let Some(hsts) = hsts
        {
            let host = url.host_str().unwrap_or_default();
            if hsts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .should_upgrade(host)
            {
                let _ = url.set_scheme("https");
                if url.port() == Some(80) {
                    let _ = url.set_port(None);
                }
            }
        }
        let mut method = request.method.clone();
        let mut body = request.body.clone();
        let mut headers = request.headers.clone();
        for hop in 0..=8 {
            policy
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .permits_request(request, &url)?;
            let credentials = request.credentials == "include"
                || (request.credentials != "omit"
                    && url.origin().ascii_serialization() == request.origin);
            let cookie = if credentials {
                cookies.get(&url, false, request.site_context(&url, &method))
            } else {
                String::new()
            };
            let cacheable = method == "GET"
                && cookie.is_empty()
                && !headers
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
                && request.cache != "no-store";
            let key = format!(
                "{}\n{}\n{:?}",
                cache.map(|(_, scope)| scope).unwrap_or_default(),
                url,
                headers
            );
            if cacheable
                && !matches!(request.cache.as_str(), "no-cache" | "reload")
                && let Some((cache, _)) = cache
                && let Some(response) = cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(&key, request.limit)?
            {
                let mut response = response;
                response.redirected = hop > 0;
                return Ok(response);
            }
            if request.cache == "only-if-cached" {
                return Err("only-if-cached cache miss".into());
            }
            let current_policy = policy
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let pinned;
            let client = if current_policy.allow_loopback {
                &self.0
            } else {
                let addresses = resolve_target(&url, &current_policy)?;
                pinned = reqwest::blocking::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_secs(15))
                    .connect_timeout(Duration::from_secs(5))
                    .resolve_to_addrs(url.host_str().ok_or("Missing request host")?, &addresses)
                    .user_agent("Wega/0.1 (Native/V8)")
                    .build()
                    .map_err(|error| error.to_string())?;
                &pinned
            };
            let mut builder = client.request(
                method
                    .parse::<reqwest::Method>()
                    .map_err(|e| e.to_string())?,
                url.clone(),
            );
            for (name, value) in &headers {
                if !["cookie", "host", "connection", "content-length"]
                    .iter()
                    .any(|blocked| name.eq_ignore_ascii_case(blocked))
                {
                    builder = builder.header(name, value);
                }
            }
            if !cookie.is_empty() {
                builder = builder.header("cookie", cookie);
            }
            if !body.is_empty() {
                builder = builder.body(body.clone());
            }
            let response = builder.send().map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let response_headers: Vec<_> = response
                .headers()
                .iter()
                .filter_map(|(name, value)| {
                    Some((name.to_string(), value.to_str().ok()?.to_owned()))
                })
                .collect();
            if credentials {
                for value in response.headers().get_all(reqwest::header::SET_COOKIE) {
                    if let Ok(value) = value.to_str() {
                        cookies.set(&url, value, false, request.site_context(&url, &method));
                    }
                }
            }
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(location) = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
            {
                if request.redirect == "error" {
                    return Err("Redirect forbidden by request".into());
                }
                if request.redirect != "manual" {
                    if hop == 8 {
                        return Err("Too many redirects".into());
                    }
                    let mut next = url.join(location).map_err(|e| e.to_string())?;
                    if url.scheme() == "https" && next.scheme() == "http" {
                        let next_host = next.host_str().unwrap_or_default();
                        let upgraded = if let Some(hsts) = hsts {
                            hsts.lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .should_upgrade(next_host)
                        } else {
                            false
                        };
                        if upgraded {
                            let _ = next.set_scheme("https");
                            if next.port() == Some(80) {
                                let _ = next.set_port(None);
                            }
                        } else {
                            return Err(
                                "Insecure redirect downgrade from HTTPS to HTTP forbidden".into()
                            );
                        }
                    }
                    policy
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .permits_request(request, &next)?;
                    if next.origin() != url.origin() {
                        headers.retain(|(name, _)| {
                            !name.eq_ignore_ascii_case("authorization")
                                && !name.eq_ignore_ascii_case("proxy-authorization")
                                && !name.eq_ignore_ascii_case("cookie")
                        });
                        if !matches!(request.mode.as_str(), "cors") {
                            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("origin"));
                        }
                    }
                    if (status == 303 && method != "HEAD")
                        || ((status == 301 || status == 302) && method == "POST")
                    {
                        method = "GET".into();
                        body.clear();
                        headers.retain(|(name, _)| {
                            !name.eq_ignore_ascii_case("content-type")
                                && !name.eq_ignore_ascii_case("content-length")
                        });
                    }
                    url = next;
                    continue;
                }
            }
            // The renderer needs only attachment metadata. The host downloader
            // streams the actual bytes independently using the same cookie jar.
            let attachment = request.top_level
                && request.destination == ResourceDestination::Document
                && (200..300).contains(&status)
                && response_headers.iter().any(|(name, value)| {
                    name.eq_ignore_ascii_case("content-disposition")
                        && value
                            .split(';')
                            .next()
                            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("attachment"))
                });
            if !attachment
                && response
                    .content_length()
                    .is_some_and(|bytes| bytes > request.limit as u64)
            {
                return Err("Response exceeds its size limit".into());
            }
            let mut bytes = Vec::new();
            if !attachment {
                let has_encoding = response_headers.iter().any(|(name, val)| {
                    name.eq_ignore_ascii_case("content-encoding")
                        && !val.eq_ignore_ascii_case("identity")
                });
                let content_len = response.content_length();
                response
                    .take(request.limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|error| error.to_string())?;
                if has_encoding
                    && let Some(compressed_len) = content_len
                    && compressed_len > 0
                {
                    let ratio = bytes.len() as u64 / compressed_len;
                    if ratio > 100 && bytes.len() > 512 * 1024 {
                        return Err(
                            "Decompression bomb detected: expansion ratio exceeded safety limit"
                                .into(),
                        );
                    }
                }
            }
            if bytes.len() > request.limit {
                return Err("Response exceeds its size limit".into());
            }
            let response = Response {
                url: url.to_string(),
                status,
                headers: response_headers,
                redirected: hop > 0,
                body: bytes,
            };
            if url.scheme() == "https"
                && let Some(hsts) = hsts
            {
                for (name, val) in &response.headers {
                    if name.eq_ignore_ascii_case("strict-transport-security")
                        && let Some(host) = url.host_str()
                    {
                        hsts.lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .update(host, val);
                    }
                }
            }
            if cacheable
                && !attachment
                && let Some((cache, _)) = cache
            {
                cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(key, &response);
            }
            return Ok(response);
        }
        Err("Too many redirects".into())
    }
}

#[derive(Clone, Debug)]
pub struct FrameState {
    pub parent: Option<u64>,
    pub committed: Option<Url>,
    pub allowed: Vec<Url>,
    pub last: Option<Url>,
    pub opaque: bool,
    pub depth: usize,
    pub detached: bool,
}

pub struct Session {
    policy: RwLock<Policy>,
    cookies: Arc<Cookies>,
    scope: String,
    identity: ServiceIdentity,
    bound: bool,
    inherited_only: AtomicBool,
    #[cfg(any(unix, windows))]
    channels: Mutex<Vec<Arc<wega_platform::ipc::Channel>>>,
    revoked: AtomicBool,
    /// Where both are needed, `navigation` is locked before `frames`, never after it.
    pub navigation: Mutex<NavigationReceipt>,
    pub frames: Mutex<HashMap<u64, FrameState>>,
}

impl Session {
    fn document_for_frame(&self, frame: Option<u64>) -> Option<Url> {
        let frame_id = frame.unwrap_or(1);
        if frame_id == 1 {
            let receipt = self
                .navigation
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            return receipt
                .committed
                .clone()
                .or_else(|| receipt.last.clone())
                .or_else(|| {
                    receipt
                        .allowed
                        .first()
                        .filter(|url| !matches!(url.scheme(), "http" | "https"))
                        .cloned()
                });
        }
        let frames = self
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let f = frames.get(&frame_id)?;
        if f.detached || f.opaque {
            return None;
        }
        f.committed.clone().or_else(|| f.last.clone()).or_else(|| {
            f.allowed
                .first()
                .filter(|url| !matches!(url.scheme(), "http" | "https"))
                .cloned()
        })
    }
    fn document(&self) -> Option<Url> {
        self.document_for_frame(None)
    }
    /// The documents `frame` is nested in, up to the page. One the broker does not know is
    /// `about:blank`, which is same-site with nothing.
    fn embedders(&self, frame: Option<u64>) -> Vec<Url> {
        let mut embedders = Vec::new();
        let mut current = frame.unwrap_or(1);
        while current != 1 && embedders.len() < 16 {
            let parent = self
                .frames
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&current)
                .and_then(|state| state.parent)
                .unwrap_or(1);
            embedders.push(
                self.document_for_frame(Some(parent))
                    .unwrap_or_else(|| Url::parse("about:blank").expect("static address")),
            );
            current = parent;
        }
        embedders
    }
    /// The cookies a script in `frame` may see and set for `url`.
    fn script_site_context(&self, url: &Url, frame: Option<u64>) -> SiteContext {
        if self
            .embedders(frame)
            .iter()
            .all(|page| Cookies::same_site(url, page))
        {
            SiteContext::SameSite
        } else {
            SiteContext::CrossSite
        }
    }
    fn script_cookie_scope(&self, url: &Url, frame: Option<u64>) -> Result<(), String> {
        if !self.bound {
            return Ok(());
        }
        let frame_id = frame.unwrap_or(1);
        if frame_id != 1 {
            let frames = self
                .frames
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let f = frames.get(&frame_id).ok_or("Unknown frame capability")?;
            if f.detached || f.opaque {
                return Err("Frame is detached or sandboxed opaque".into());
            }
        }
        let document = self
            .document_for_frame(frame)
            .ok_or("No document cookie authority")?;
        if !matches!(document.scheme(), "http" | "https") || document.origin() != url.origin() {
            return Err("Cookie document origin mismatch".into());
        }
        Ok(())
    }
    fn detach_frame(&self, frame_id: u64) {
        let mut frames = self
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut to_remove = vec![frame_id];
        let mut i = 0;
        while i < to_remove.len() {
            let parent_id = to_remove[i];
            for (id, state) in frames.iter() {
                if state.parent == Some(parent_id) && !to_remove.contains(id) {
                    to_remove.push(*id);
                }
            }
            i += 1;
        }
        for id in to_remove {
            if let Some(f) = frames.get_mut(&id) {
                f.detached = true;
                f.committed = None;
                f.last = None;
                f.allowed.clear();
            }
        }
    }
}

#[derive(Default)]
pub struct NavigationReceipt {
    pub allowed: Vec<Url>,
    pub committed: Option<Url>,
    last: Option<Url>,
    /// The document that was showing when this navigation began, as the broker saw it.
    initiator: Option<Url>,
}

struct Jar {
    cookies: Weak<Cookies>,
    partition: PartitionId,
}

pub fn principal(url: &Url) -> Principal {
    Principal {
        origin: if matches!(url.scheme(), "http" | "https") {
            Origin::Tuple(url.origin().ascii_serialization())
        } else {
            Origin::Opaque
        },
        top_level_site: Cookies::site(url),
    }
}

fn nonce() -> Result<[u8; 16], String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    if bytes == [0; 16] {
        return Err("Invalid identity entropy".into());
    }
    Ok(bytes)
}
pub struct SessionHandle {
    broker: Arc<Broker>,
    pub session: Arc<Session>,
    token: String,
}
impl SessionHandle {
    pub fn cookie_jar(&self) -> &Cookies {
        &self.session.cookies
    }
    pub fn identity(&self) -> ServiceIdentity {
        self.session.identity
    }
    pub fn begin_navigation(&self, url: &Url) {
        self.begin(url, self.session.document());
    }
    /// Send the current document's form again. The document that first submitted it stays the
    /// initiator; otherwise reloading would make a cross-site post look same-site.
    pub fn begin_resubmission(&self, url: &Url) {
        self.begin(url, None);
    }
    fn begin(&self, url: &Url, initiator: Option<Url>) {
        let mut receipt = self
            .session
            .navigation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut base = url.clone();
        base.set_fragment(None);
        let committed = receipt
            .last
            .as_ref()
            .filter(|last| {
                let mut last = (*last).clone();
                last.set_fragment(None);
                last == base
            })
            .map(|_| url.clone());
        if committed.is_none() {
            self.broker
                .sockets
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .revoke(self.session.identity.service);
        }
        // A navigation that never committed leaves the earlier document showing.
        if initiator.is_some() {
            receipt.initiator = initiator;
        }
        receipt.last = None;
        receipt.allowed = vec![url.clone()];
        receipt.committed = committed.clone();

        let mut frames = self
            .session
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        frames.clear();
        frames.insert(
            1,
            FrameState {
                parent: None,
                committed,
                allowed: vec![url.clone()],
                last: None,
                opaque: false,
                depth: 0,
                detached: false,
            },
        );
    }
    pub fn detach_frame(&self, frame: u64) {
        self.session.detach_frame(frame);
    }
    pub fn take_frame_committed_principal(&self, frame: u64, claimed: Option<&str>) -> Principal {
        if frame == 1 {
            return self.take_committed_principal(claimed);
        }
        let mut frames = self
            .session
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(f) = frames.get_mut(&frame) else {
            return Principal {
                origin: Origin::Opaque,
                top_level_site: None,
            };
        };
        if f.detached || f.opaque {
            return Principal {
                origin: Origin::Opaque,
                top_level_site: None,
            };
        }
        let observed = f.committed.take().filter(|observed| {
            claimed
                .and_then(|url| Url::parse(url).ok())
                .is_some_and(|url| url.origin() == observed.origin())
        });
        if let Some(url) = observed {
            let principal = principal(&url);
            f.last = Some(url);
            principal
        } else {
            Principal {
                origin: Origin::Opaque,
                top_level_site: None,
            }
        }
    }
    /// Host-only attribution from a browser-approved navigation and broker-observed response.
    pub fn take_committed_principal(&self, claimed: Option<&str>) -> Principal {
        let mut receipt = self
            .session
            .navigation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let observed = receipt.committed.take().filter(|observed| {
            claimed
                .and_then(|url| Url::parse(url).ok())
                .is_some_and(|url| url.origin() == observed.origin())
        });
        if let Some(url) = observed {
            let principal = principal(&url);
            receipt.last = Some(url.clone());
            let mut frames = self
                .session
                .frames
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(f) = frames.get_mut(&1) {
                f.last = Some(url);
            }
            principal
        } else {
            Principal {
                origin: Origin::Opaque,
                top_level_site: None,
            }
        }
    }
    pub fn revoke(&self) {
        self.session.revoked.store(true, Ordering::Release);
        self.broker
            .sockets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .revoke(self.session.identity.service);
        #[cfg(any(unix, windows))]
        for channel in self
            .session
            .channels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
        {
            let _ = channel.shutdown(std::net::Shutdown::Both);
        }
        if let Ok(mut storage) = self.broker.storage.try_lock() {
            storage.revoke(self.session.identity.service);
        }
        self.broker
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.token);
    }
    pub fn download_cookies(&self, url: &Url) -> Result<String, String> {
        if self.session.revoked.load(Ordering::Acquire)
            || !self
                .session
                .policy
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .permits(url)
        {
            return Err("Download session is revoked or blocked".into());
        }
        Ok(self.session.cookies.netscape(url))
    }
    pub fn endpoint(&self) -> (String, String) {
        (
            self.broker
                .address
                .map(|a| a.to_string())
                .unwrap_or_default(),
            self.token.clone(),
        )
    }
    pub fn hsts(&self) -> &Mutex<HstsPolicy> {
        &self.broker.hsts
    }
    pub fn set_policy(&self, policy: Policy) {
        *self
            .session
            .policy
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = policy;
    }
    pub fn clear_site_data(&self, origin: &str) -> Result<(), String> {
        let root = PathBuf::from(&self.session.scope);
        if let Ok(url) = Url::parse(origin) {
            let _ = self.session.cookies.clear_site(&url);
        }
        self.broker
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear_scope(&self.session.scope);
        self.broker.clear_site_data(&root, origin)
    }
    pub fn clear_all_data(&self) -> Result<(), String> {
        self.session.cookies.clear();
        self.broker
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear_scope(&self.session.scope);
        let root = PathBuf::from(&self.session.scope);
        self.broker.clear_all_data(&root)
    }
}
impl Drop for SessionHandle {
    fn drop(&mut self) {
        self.revoke();
    }
}

#[cfg(any(unix, windows))]
impl SessionHandle {
    /// Each preconnected endpoint is tied to this service, independent of a token
    /// supplied inside the packet. This session can no longer use the TCP listener.
    pub fn inherited_channels(
        &self,
        count: usize,
    ) -> Result<Vec<wega_platform::ipc::Channel>, String> {
        use wega_platform::ipc::Channel;
        if !self.session.bound
            || count == 0
            || count > 4
            || self.session.revoked.load(Ordering::Acquire)
        {
            return Err("Invalid inherited broker session".into());
        }
        if self.session.inherited_only.swap(true, Ordering::AcqRel) {
            return Err("Broker transport already selected".into());
        }
        // Serialize publication with revoke(), including the revoked check. A
        // revocation during setup must not miss a newly created idle endpoint.
        let mut published = self
            .session
            .channels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.session.revoked.load(Ordering::Acquire) {
            return Err("Revoked broker capability".into());
        }
        let mut children = Vec::new();
        let mut controllers = Vec::new();
        for _ in 0..count {
            let (server, child) = Channel::pair().map_err(|error| error.to_string())?;
            server
                .set_write_timeout(Some(Duration::from_secs(5)))
                .map_err(|error| error.to_string())?;
            let controller = Arc::new(server.try_clone().map_err(|error| error.to_string())?);
            controllers.push(controller.clone());
            let broker = self.broker.clone();
            let expected = self.session.clone();
            std::thread::Builder::new()
                .name("wega-broker-channel".into())
                .spawn(move || {
                    let _shutdown = ChannelShutdown(controller);
                    let mut stream = server;
                    loop {
                        let _ = stream.set_read_timeout(None);
                        let mut first = [0_u8];
                        if stream.read_exact(&mut first).is_err() {
                            break;
                        }
                        if stream
                            .set_read_timeout(Some(Duration::from_secs(20)))
                            .is_err()
                        {
                            break;
                        }
                        let mut connection = Connection::Inherited(stream);
                        let result =
                            broker.accept(&mut connection, Some(&expected), Some(first[0]));
                        let failed = match result {
                            Ok(Some(done)) => !done.recv().unwrap_or(false),
                            Ok(None) => false,
                            Err(error) => {
                                reject_inherited_request(&mut connection, error);
                                true
                            }
                        };
                        let Connection::Inherited(returned) = connection else {
                            unreachable!()
                        };
                        stream = returned;
                        if failed || expected.revoked.load(Ordering::Acquire) {
                            break;
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
            children.push(child);
        }
        *published = controllers;
        Ok(children)
    }
}

#[cfg(any(unix, windows))]
fn reject_inherited_request(connection: &mut Connection, error: String) {
    let delivered = write_packet(connection, &Reply::Rejected(error), &[]).is_ok();
    // DisconnectNamedPipe discards unread replies. The client closes its channel
    // after reading a terminal rejection; wait for EOF before disconnecting.
    // FlushFileBuffers would let hostile content block this thread indefinitely.
    #[cfg(windows)]
    if delivered && let Connection::Inherited(channel) = connection {
        let _ = channel.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = channel.read(&mut [0_u8]);
    }
    #[cfg(not(windows))]
    let _ = delivered;
}

/// Why a request of an authenticated worker was not started.
enum Refused {
    /// It may not be made; the channel stays usable.
    Request(String),
    /// Answering it failed, so the channel's framing is lost.
    Connection(String),
}
impl From<String> for Refused {
    fn from(error: String) -> Self {
        Self::Request(error)
    }
}
impl From<&str> for Refused {
    fn from(error: &str) -> Self {
        Self::Request(error.into())
    }
}

struct Completion {
    done: Option<mpsc::Sender<bool>>,
    reusable: bool,
}
#[cfg(any(unix, windows))]
struct ChannelShutdown(Arc<wega_platform::ipc::Channel>);
#[cfg(any(unix, windows))]
impl Drop for ChannelShutdown {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}
impl Drop for Completion {
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            let _ = done.send(self.reusable);
        }
    }
}
type Job = Box<dyn FnOnce() + Send>;
pub struct Broker {
    address: Option<SocketAddr>,
    sessions: Mutex<HashMap<String, Weak<Session>>>,
    jars: Mutex<HashMap<PathBuf, Jar>>,
    cache: Mutex<Cache>,
    pub hsts: Mutex<HstsPolicy>,
    storage: Mutex<services::StorageHub>,
    sockets: Mutex<websocket::Sockets>,
    socket_runtime: tokio::runtime::Runtime,
    jobs: mpsc::SyncSender<Job>,
    client: LocalClient,
}
impl Drop for Broker {
    fn drop(&mut self) {
        if let Some(address) = &self.address {
            let _ = TcpStream::connect_timeout(address, Duration::from_millis(100));
        }
    }
}
impl Broker {
    pub fn shared() -> Result<Arc<Self>, String> {
        static SHARED: OnceLock<Result<Arc<Broker>, String>> = OnceLock::new();
        SHARED
            .get_or_init(|| {
                #[cfg(any(unix, windows))]
                let bind_tcp = false;
                #[cfg(not(any(unix, windows)))]
                let bind_tcp = true;
                Self::new_with_tcp(bind_tcp)
            })
            .clone()
    }
    pub fn new() -> Result<Arc<Self>, String> {
        Self::new_with_tcp(true)
    }
    fn new_with_tcp(bind_tcp: bool) -> Result<Arc<Self>, String> {
        let (listener, address) = if bind_tcp {
            let listener =
                TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
            let address = listener.local_addr().map_err(|e| e.to_string())?;
            (Some(listener), Some(address))
        } else {
            (None, None)
        };
        let (jobs, receiver) = mpsc::sync_channel::<Job>(32);
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..4 {
            let receiver = receiver.clone();
            std::thread::Builder::new()
                .name(format!("wega-broker-{index}"))
                .spawn(move || {
                    loop {
                        let Ok(job) = receiver
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .recv()
                        else {
                            break;
                        };
                        job();
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        let broker = Arc::new(Self {
            address,
            sessions: Default::default(),
            jars: Default::default(),
            cache: Default::default(),
            hsts: Default::default(),
            storage: Default::default(),
            sockets: Default::default(),
            socket_runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .max_blocking_threads(2)
                .enable_all()
                .build()
                .map_err(|error| error.to_string())?,
            jobs,
            client: LocalClient::new()?,
        });
        if let Some(listener) = listener {
            let weak = Arc::downgrade(&broker);
            std::thread::Builder::new()
                .name("wega-broker-accept".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        let Some(broker) = weak.upgrade() else { break };
                        if let Ok(stream) = stream {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));
                            let mut stream = Connection::Tcp(stream);
                            let result = broker.accept(&mut stream, None, None);
                            if let Err(error) = result {
                                let _ = write_packet(&mut stream, &Reply::Error(error), &[]);
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(broker)
    }
    pub fn open_session(
        self: &Arc<Self>,
        directory: PathBuf,
        policy: Policy,
    ) -> Result<SessionHandle, String> {
        self.open_session_kind(directory, policy, false)
    }
    pub fn open_bound_session(
        self: &Arc<Self>,
        directory: PathBuf,
        policy: Policy,
    ) -> Result<SessionHandle, String> {
        self.open_session_kind(directory, policy, true)
    }
    pub fn clear_site_data(&self, root: &std::path::Path, origin: &str) -> Result<(), String> {
        self.storage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear_origin(root, origin)
    }
    pub fn clear_all_data(&self, root: &std::path::Path) -> Result<(), String> {
        self.storage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear_all(root)
    }
    fn open_session_kind(
        self: &Arc<Self>,
        directory: PathBuf,
        policy: Policy,
        bound: bool,
    ) -> Result<SessionHandle, String> {
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let directory = directory
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let mut jars = self
            .jars
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        jars.retain(|_, jar| jar.cookies.strong_count() > 0);
        let (cookies, partition) = if let Some((cookies, partition)) =
            jars.get(&directory).and_then(|jar| {
                jar.cookies
                    .upgrade()
                    .map(|cookies| (cookies, jar.partition))
            }) {
            (cookies, partition)
        } else {
            let jar = Arc::new(Cookies::default());
            jar.set_directory(directory.clone());
            let partition = PartitionId(nonce()?);
            jars.insert(
                directory.clone(),
                Jar {
                    cookies: Arc::downgrade(&jar),
                    partition,
                },
            );
            (jar, partition)
        };
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let session = Arc::new(Session {
            identity: ServiceIdentity {
                service: ServiceSessionId(nonce()?),
                partition,
            },
            bound,
            inherited_only: AtomicBool::new(false),
            #[cfg(any(unix, windows))]
            channels: Mutex::new(Vec::new()),
            revoked: AtomicBool::new(false),
            navigation: Mutex::new(NavigationReceipt::default()),
            frames: Mutex::new(HashMap::new()),
            policy: RwLock::new(policy),
            cookies,
            scope: directory.to_string_lossy().into_owned(),
        });
        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions.retain(|_, session| session.strong_count() > 0);
        sessions.insert(token.clone(), Arc::downgrade(&session));
        Ok(SessionHandle {
            broker: self.clone(),
            session,
            token,
        })
    }
    fn accept(
        self: &Arc<Self>,
        stream: &mut Connection,
        expected: Option<&Arc<Session>>,
        first: Option<u8>,
    ) -> Result<Option<mpsc::Receiver<bool>>, String> {
        let (request, bytes): (WireRequest, usize) = read_header_prefix(stream, first)?;
        let token = match &request {
            WireRequest::Fetch { token, .. }
            | WireRequest::CookieGet { token, .. }
            | WireRequest::CookieSet { token, .. }
            | WireRequest::Resource { token, .. }
            | WireRequest::FrameDetach { token, .. } => token,
        };
        let session = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(token)
            .and_then(Weak::upgrade)
            .ok_or("Invalid broker capability")?;
        if session.revoked.load(Ordering::Acquire) {
            return Err("Revoked broker capability".into());
        }
        if expected.is_some_and(|expected| !Arc::ptr_eq(expected, &session))
            || (expected.is_none() && session.inherited_only.load(Ordering::Acquire))
        {
            return Err("Broker endpoint/session mismatch".into());
        }
        let identity = match &request {
            WireRequest::Fetch { identity, .. }
            | WireRequest::CookieGet { identity, .. }
            | WireRequest::CookieSet { identity, .. }
            | WireRequest::Resource { identity, .. }
            | WireRequest::FrameDetach { identity, .. } => identity,
        };
        if session.bound && *identity != Some(session.identity) {
            return Err("Broker service/partition mismatch".into());
        }
        // The worker is who it claims to be, so a request it may not make now is refused without
        // closing the channel: a page that is being left, or a frame that was just removed, can
        // still send one. Closing would cost the next page its few channels.
        match self.dispatch(stream, &session, request, bytes) {
            Err(Refused::Request(error)) if bytes <= MAX_BODY => {
                let unread = bytes as u64;
                let mut body = Read::take(&mut *stream, unread);
                let drained = std::io::copy(&mut body, &mut std::io::sink());
                if !drained.is_ok_and(|read| read == unread) {
                    return Err(error);
                }
                write_packet(stream, &Reply::Error(error), &[]).map(|_| None)
            }
            Err(Refused::Request(error) | Refused::Connection(error)) => Err(error),
            Ok(completed) => Ok(completed),
        }
    }
    /// Answers or starts a request of an authenticated worker. `bytes` of its body are unread
    /// when this refuses it.
    fn dispatch(
        self: &Arc<Self>,
        stream: &mut Connection,
        session: &Arc<Session>,
        request: WireRequest,
        bytes: usize,
    ) -> Result<Option<mpsc::Receiver<bool>>, Refused> {
        let session = session.clone();
        match request {
            WireRequest::FrameDetach { frame, .. } => {
                if bytes != 0 {
                    return Err("Invalid frame detach packet".into());
                }
                session.detach_frame(frame);
                write_packet(stream, &Reply::Done, &[])
                    .map(|_| None)
                    .map_err(Refused::Connection)
            }
            WireRequest::Resource { request, frame, .. } => {
                if !session.bound {
                    return Err("Resources require a bound service".into());
                }
                let mut stream = stream.try_clone().map_err(|error| error.to_string())?;
                let broker = self.clone();
                let (done, completed) = mpsc::channel();
                self.jobs
                    .try_send(Box::new(move || {
                        let mut completion = Completion {
                            done: Some(done),
                            reusable: false,
                        };
                        let mut body = vec![0; bytes];
                        if stream.read_exact(&mut body).is_err() {
                            return;
                        }
                        let result = broker.resource(&session, request, body, frame);
                        let result = if session.revoked.load(Ordering::Acquire) {
                            Err("Revoked resource response".into())
                        } else {
                            result
                        };
                        let written = match result {
                            Ok(body) => write_packet(&mut stream, &Reply::Resource, &body),
                            Err(error) => write_packet(&mut stream, &Reply::Error(error), &[]),
                        };
                        completion.reusable = written.is_ok();
                    }))
                    .map_err(|_| "Shared resource queue is full".to_string())?;
                Ok(Some(completed))
            }

            WireRequest::CookieGet {
                url,
                script,
                context,
                netscape,
                frame,
                ..
            } => {
                if bytes != 0 {
                    return Err("Unexpected cookie body".into());
                };
                if session.bound && (!script || netscape) {
                    return write_packet(stream, &Reply::Cookie(String::new()), &[])
                        .map(|_| None)
                        .map_err(Refused::Connection);
                }
                let url = Url::parse(&url).map_err(|e| e.to_string())?;
                session.script_cookie_scope(&url, frame)?;
                let context = if session.bound {
                    session.script_site_context(&url, frame)
                } else {
                    context
                };
                let mut policy_url = url.clone();
                if url.scheme() == "ws" {
                    let _ = policy_url.set_scheme("http");
                }
                if url.scheme() == "wss" {
                    let _ = policy_url.set_scheme("https");
                }
                let mut policy = session
                    .policy
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                // Offline stops network I/O, not local document.cookie access.
                if script {
                    policy.offline = false;
                }
                let value = if policy.permits(&policy_url) {
                    if netscape {
                        session.cookies.netscape(&url)
                    } else {
                        session.cookies.get(&url, script, context)
                    }
                } else {
                    String::new()
                };
                write_packet(stream, &Reply::Cookie(String::new()), value.as_bytes())
                    .map(|_| None)
                    .map_err(Refused::Connection)
            }
            WireRequest::CookieSet {
                url,
                value,
                script,
                context,
                frame,
                ..
            } => {
                if bytes != 0 || value.len() > 4096 {
                    return Err("Invalid cookie request".into());
                };
                if session.bound && !script {
                    return write_packet(stream, &Reply::Done, &[])
                        .map(|_| None)
                        .map_err(Refused::Connection);
                }
                let url = Url::parse(&url).map_err(|e| e.to_string())?;
                session.script_cookie_scope(&url, frame)?;
                let context = if session.bound {
                    session.script_site_context(&url, frame)
                } else {
                    context
                };
                let mut policy = session
                    .policy
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                if script {
                    policy.offline = false;
                }
                if policy.permits(&url) {
                    session.cookies.set(&url, &value, script, context)
                };
                write_packet(stream, &Reply::Done, &[])
                    .map(|_| None)
                    .map_err(Refused::Connection)
            }
            WireRequest::Fetch { mut request, .. } => {
                request.validate()?;
                if bytes > MAX_BODY {
                    return Err("Upload exceeds its size limit".into());
                };
                let mut origin_header = None;
                if session.bound {
                    if request.top_level {
                        let receipt = session
                            .navigation
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if request.destination != ResourceDestination::Document
                            || !receipt
                                .allowed
                                .iter()
                                .any(|url| url.as_str() == request.url)
                        {
                            return Err(
                                "Document request lacks browser navigation authority".into()
                            );
                        }
                        // Form posts name the submitting document. The worker's claim is not
                        // trusted: a server uses Origin and SameSite to reject forged posts.
                        if !matches!(request.method.as_str(), "GET" | "HEAD") {
                            let initiator = receipt
                                .initiator
                                .clone()
                                .ok_or("Form submission has no initiating document")?;
                            let origin = initiator.origin();
                            // As in Fetch, a cross-origin redirect by a third party taints it.
                            let position = receipt
                                .allowed
                                .iter()
                                .position(|url| url.as_str() == request.url)
                                .unwrap_or_default();
                            let tainted = receipt.allowed[..=position].windows(2).any(|hop| {
                                hop[0].origin() != hop[1].origin() && hop[0].origin() != origin
                            });
                            origin_header = Some(if tainted {
                                "null".into()
                            } else {
                                origin.ascii_serialization()
                            });
                            request.initiator = Some(initiator);
                        }
                        request.origin = Url::parse(&request.url)
                            .map_err(|error| error.to_string())?
                            .origin()
                            .ascii_serialization();
                    } else if request.destination == ResourceDestination::Iframe {
                        let frame_id = request.frame.ok_or("Iframe request missing frame id")?;
                        if frame_id == 1 {
                            return Err("Frame id 1 is reserved for top-level document".into());
                        }
                        let parent_id = request.parent_frame.unwrap_or(1);
                        let parent_doc = session
                            .document_for_frame(Some(parent_id))
                            .ok_or("Parent frame has no committed document")?;
                        let (parent_depth, live_count) = {
                            let frames = session
                                .frames
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            let parent_depth = if parent_id == 1 {
                                0
                            } else {
                                frames
                                    .get(&parent_id)
                                    .map(|f| f.depth)
                                    .ok_or("Parent frame not found in broker")?
                            };
                            let live_count =
                                frames.values().filter(|frame| !frame.detached).count();
                            (parent_depth, live_count)
                        };
                        if parent_depth + 1 > 8 {
                            return Err("Frame depth limit exceeded".into());
                        }
                        if live_count >= 32 {
                            return Err("Live frame limit exceeded".into());
                        }
                        let initiator = request
                            .initiator
                            .as_ref()
                            .ok_or("Iframe navigation missing initiator")?;
                        if initiator.origin() != parent_doc.origin() {
                            return Err("Iframe initiator does not match parent origin".into());
                        }
                        let target = Url::parse(&request.url).map_err(|e| e.to_string())?;
                        session
                            .policy
                            .read()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .permits_request(&request, &target)?;
                        request.origin = parent_doc.origin().ascii_serialization();
                        request.initiator = Some(parent_doc);
                        request.embedders = session.embedders(Some(parent_id));
                        let mut frames = session
                            .frames
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if frames.len() >= 1024 {
                            frames.retain(|_, frame| !frame.detached);
                        }
                        let state = frames.entry(frame_id).or_insert_with(|| FrameState {
                            parent: Some(parent_id),
                            committed: None,
                            allowed: Vec::new(),
                            last: None,
                            opaque: false,
                            depth: parent_depth + 1,
                            detached: false,
                        });
                        state.detached = false;
                        state.allowed = vec![target];
                    } else {
                        let frame_id = request.frame.unwrap_or(1);
                        let document = session
                            .document_for_frame(Some(frame_id))
                            .ok_or("No document fetch authority")?;
                        let origin = document.origin().ascii_serialization();
                        // A sandboxed frame has an opaque origin and gets no credentials.
                        let sandboxed = frame_id != 1 && request.origin == "null";
                        if request.origin != origin && !sandboxed {
                            return Err(format!(
                                "Spoofed request origin '{}' does not match session origin '{origin}'",
                                request.origin
                            )
                            .into());
                        }
                        if request.initiator.as_ref().is_some_and(|url| {
                            url.origin().ascii_serialization() != origin
                                || (origin == "null" && url != &document)
                        }) {
                            return Err("Spoofed request initiator".into());
                        }
                        if sandboxed {
                            request.credentials = "omit".into();
                        } else {
                            request.origin = origin;
                        }
                        request.initiator = Some(document);
                        request.embedders = session.embedders(Some(frame_id));
                    }
                }
                if session.bound {
                    request.redirect = "manual".into();
                    let referer = request
                        .headers
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case("referer"))
                        .and_then(|(_, value)| Url::parse(value).ok())
                        .filter(|offered| {
                            request
                                .initiator
                                .as_ref()
                                .is_some_and(|document| offered.origin() == document.origin())
                        });
                    request.headers.retain(|(name, _)| {
                        !name.eq_ignore_ascii_case("origin")
                            && !name.eq_ignore_ascii_case("referer")
                    });
                    if let Some(mut referer) = referer {
                        referer.set_fragment(None);
                        let _ = referer.set_username("");
                        let _ = referer.set_password(None);
                        request
                            .headers
                            .push(("referer".into(), referer.to_string()));
                    }
                    if !matches!(request.method.as_str(), "GET" | "HEAD")
                        || matches!(
                            request.destination,
                            ResourceDestination::Fetch
                                | ResourceDestination::Module
                                | ResourceDestination::Xhr
                                | ResourceDestination::Font
                        )
                    {
                        request.headers.push((
                            "origin".into(),
                            origin_header.unwrap_or_else(|| request.origin.clone()),
                        ));
                    }
                }
                let mut stream = stream.try_clone().map_err(|e| e.to_string())?;
                let client = self.client.clone();
                // Cache/session data outlives the native page only for this bounded job.
                let broker = self.clone();
                let (done, completed) = mpsc::channel();
                self.jobs
                    .try_send(Box::new(move || {
                        let mut completion = Completion {
                            done: Some(done),
                            reusable: false,
                        };
                        let mut body_read = false;
                        let result = (|| {
                            if session.revoked.load(Ordering::Acquire) {
                                return Err("Revoked broker capability".into());
                            }
                            request.body = vec![0; bytes];
                            stream
                                .read_exact(&mut request.body)
                                .map_err(|e| e.to_string())?;
                            body_read = true;
                            broker.cors_before(&mut request, &session)?;
                            let mut response = client.fetch_cached(
                                &request,
                                &session.policy,
                                &session.cookies,
                                Some((&broker.cache, &session.scope)),
                                Some(&broker.hsts),
                            )?;
                            if request.top_level {
                                let mut receipt = session
                                    .navigation
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                                if receipt
                                    .allowed
                                    .iter()
                                    .any(|url| url.as_str() == request.url)
                                {
                                    if (300..400).contains(&response.status) {
                                        if let Some(next) = response
                                            .headers
                                            .iter()
                                            .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                                            .and_then(|(_, location)| {
                                                Url::parse(&response.url).ok()?.join(location).ok()
                                            })
                                            && receipt.allowed.len() < 10
                                        {
                                            receipt.allowed.push(next);
                                        }
                                    } else {
                                        receipt.committed = Url::parse(&response.url).ok();
                                    }
                                }
                            } else if request.destination == ResourceDestination::Iframe
                                && let Some(frame_id) = request.frame
                            {
                                    // Before locking the frames: this takes the navigation lock, and
                                    // committing a page takes the frames while it holds that one.
                                    let ancestors = session.embedders(Some(frame_id));
                                    let mut frames = session
                                        .frames
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                                    if let Some(f) = frames.get_mut(&frame_id) {
                                        if (300..400).contains(&response.status) {
                                            if let Some(next) = response
                                                .headers
                                                .iter()
                                                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                                                .and_then(|(_, location)| {
                                                    Url::parse(&response.url).ok()?.join(location).ok()
                                                })
                                                && f.allowed.len() < 10
                                            {
                                                f.allowed.push(next);
                                            }
                                        } else {
                                            let response_url = Url::parse(&response.url).ok();
                                            if let Some(ref r_url) = response_url {
                                                let ancestor_refs: Vec<&Url> = ancestors.iter().collect();
                                                let xfo_values: Vec<&str> = response
                                                    .headers
                                                    .iter()
                                                    .filter(|(n, _)| n.eq_ignore_ascii_case("x-frame-options"))
                                                    .map(|(_, v)| v.as_str())
                                                    .collect();
                                                if !wega_security::csp::x_frame_options_allows(&xfo_values, &ancestor_refs, r_url) {
                                                    return Err("X-Frame-Options forbids embedding".into());
                                                }
                                                let mut csp = wega_security::csp::Csp::default();
                                                for (n, v) in &response.headers {
                                                    if n.eq_ignore_ascii_case("content-security-policy") {
                                                        csp.add(v);
                                                    }
                                                }
                                                if !csp.allows_ancestors(&ancestor_refs, r_url) {
                                                    return Err("Content Security Policy frame-ancestors forbids embedding".into());
                                                }
                                            }
                                            f.committed = response_url;
                                        }
                                    }
                            }
                            broker.cors_after(&request, &session, &mut response)?;
                            if session.revoked.load(Ordering::Acquire) {
                                return Err("Revoked broker response".into());
                            }
                            Ok(response)
                        })();
                        let written = match result {
                            Ok(mut response) => {
                                let body = std::mem::take(&mut response.body);
                                write_packet(&mut stream, &Reply::Response(response), &body)
                            }
                            Err(error) => write_packet(&mut stream, &Reply::Error(error), &[]),
                        };
                        // A partial body, failed reply or panic destroys framing.
                        // Never read another request on that channel afterward.
                        completion.reusable = body_read && written.is_ok();
                    }))
                    .map_err(|_| "Shared network queue is full".to_string())?;
                Ok(Some(completed))
            }
        }
    }
}

#[derive(Clone)]
enum Endpoint {
    Tcp(SocketAddr),
    #[cfg(any(unix, windows))]
    Inherited(Arc<connection::Pool>),
}
#[derive(Clone)]
pub struct Remote {
    endpoint: Endpoint,
    token: String,
    identity: Option<ServiceIdentity>,
    /// The iframe whose document makes these requests; `None` is the page itself.
    frame: Option<u64>,
}
impl Remote {
    /// The same connection, making requests for the document in `frame`.
    pub fn for_frame(&self, frame: Option<u64>) -> Self {
        Self {
            frame,
            ..self.clone()
        }
    }
    pub fn is_bound(&self) -> bool {
        self.identity.is_some()
    }
    pub fn new(address: &str, token: String) -> Result<Self, String> {
        let address: SocketAddr = address.parse().map_err(|_| "Invalid broker address")?;
        if !address.ip().is_loopback() || token.len() != 64 {
            return Err("Invalid broker capability".into());
        };
        Ok(Self {
            endpoint: Endpoint::Tcp(address),
            token,
            identity: None,
            frame: None,
        })
    }
    pub fn bound(address: &str, token: String, identity: ServiceIdentity) -> Result<Self, String> {
        let mut remote = Self::new(address, token)?;
        remote.identity = Some(identity);
        Ok(remote)
    }
    #[cfg(any(unix, windows))]
    pub fn inherited(
        channels: Vec<wega_platform::ipc::Channel>,
        token: String,
        identity: ServiceIdentity,
    ) -> Result<Self, String> {
        if token.len() != 64 {
            return Err("Invalid broker capability".into());
        }
        Ok(Self {
            endpoint: Endpoint::Inherited(Arc::new(connection::Pool::new(channels)?)),
            token,
            identity: Some(identity),
            frame: None,
        })
    }
    fn call(&self, request: impl Serialize, body: &[u8]) -> Result<(Reply, Vec<u8>), String> {
        #[cfg(any(unix, windows))]
        if let Endpoint::Inherited(pool) = &self.endpoint {
            let (reply, body) = pool.call(|stream| {
                write_packet(stream, &request, body).map_err(std::io::Error::other)?;
                let (reply, len): (Reply, usize) =
                    read_header(stream).map_err(std::io::Error::other)?;
                let mut body = vec![0; len];
                stream.read_exact(&mut body)?;
                // Terminal rejections close the slot after receipt. Ordinary
                // request errors (CORS, resource failures) keep it reusable.
                if let Reply::Rejected(error) = reply {
                    return Err(std::io::Error::other(error));
                }
                Ok((reply, body))
            })?;
            return if let Reply::Error(error) = reply {
                Err(error)
            } else {
                Ok((reply, body))
            };
        }
        let address = match self.endpoint {
            Endpoint::Tcp(address) => address,
            #[cfg(any(unix, windows))]
            Endpoint::Inherited(_) => unreachable!(),
        };
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
            .map_err(|e| e.to_string())?;
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        write_packet(&mut stream, &request, body)?;
        let (reply, len) = read_header(&mut stream)?;
        let mut body = vec![0; len];
        stream.read_exact(&mut body).map_err(|e| e.to_string())?;
        if let Reply::Error(error) = reply {
            return Err(error);
        };
        Ok((reply, body))
    }
    pub fn resource(&self, request: ResourceRequest, body: &[u8]) -> Result<Vec<u8>, String> {
        // Storage stays with the page: a third-party frame gets none until it is partitioned.
        let frame = match request {
            ResourceRequest::WebSocketOpen { .. } => self.frame,
            _ => None,
        };
        self.resource_frame(request, body, frame)
    }
    pub fn resource_frame(
        &self,
        request: ResourceRequest,
        body: &[u8],
        frame: Option<u64>,
    ) -> Result<Vec<u8>, String> {
        let (reply, body) = self.call(
            WireRequest::Resource {
                identity: self.identity,
                token: self.token.clone(),
                request,
                frame,
            },
            body,
        )?;
        if matches!(reply, Reply::Resource) {
            Ok(body)
        } else {
            Err("Invalid resource reply".into())
        }
    }
    pub fn detach_frame(&self, frame: u64) -> Result<(), String> {
        let (reply, _) = self.call(
            WireRequest::FrameDetach {
                identity: self.identity,
                token: self.token.clone(),
                frame,
            },
            &[],
        )?;
        if matches!(reply, Reply::Done) {
            Ok(())
        } else {
            Err("Invalid detach reply".into())
        }
    }

    pub fn fetch(&self, request: &Request) -> Result<Response, String> {
        request.validate()?;
        let framed;
        let request = if self.frame.is_some() && request.frame.is_none() && !request.top_level {
            framed = Request {
                frame: self.frame,
                ..request.clone()
            };
            &framed
        } else {
            request
        };
        let (reply, body) = self.call(
            FetchCall::Fetch {
                identity: self.identity,
                token: &self.token,
                request,
            },
            &request.body,
        )?;
        if let Reply::Response(mut response) = reply {
            if body.len() > request.limit {
                return Err("Broker response exceeds request limit".into());
            }
            response.body = body;
            Ok(response)
        } else {
            Err("Invalid broker response".into())
        }
    }
    pub fn cookie_get(&self, url: &Url, script: bool) -> Result<String, String> {
        self.cookie_read(url, script, SiteContext::SameSite, false)
    }
    pub fn cookie_read(
        &self,
        url: &Url,
        script: bool,
        context: SiteContext,
        netscape: bool,
    ) -> Result<String, String> {
        self.cookie_read_frame(url, script, context, netscape, None)
    }
    pub fn cookie_read_frame(
        &self,
        url: &Url,
        script: bool,
        context: SiteContext,
        netscape: bool,
        frame: Option<u64>,
    ) -> Result<String, String> {
        let (reply, body) = self.call(
            WireRequest::CookieGet {
                identity: self.identity,
                token: self.token.clone(),
                url: url.to_string(),
                script,
                context,
                netscape,
                frame,
            },
            &[],
        )?;
        if let Reply::Cookie(value) = reply {
            if body.is_empty() {
                Ok(value)
            } else {
                String::from_utf8(body).map_err(|e| e.to_string())
            }
        } else {
            Err("Invalid cookie response".into())
        }
    }
    pub fn cookie_set(&self, url: &Url, value: &str, script: bool) -> Result<(), String> {
        self.cookie_write(url, value, script, SiteContext::SameSite)
    }
    pub fn cookie_write(
        &self,
        url: &Url,
        value: &str,
        script: bool,
        context: SiteContext,
    ) -> Result<(), String> {
        self.cookie_write_frame(url, value, script, context, None)
    }
    pub fn cookie_write_frame(
        &self,
        url: &Url,
        value: &str,
        script: bool,
        context: SiteContext,
        frame: Option<u64>,
    ) -> Result<(), String> {
        let (reply, _) = self.call(
            WireRequest::CookieSet {
                identity: self.identity,
                token: self.token.clone(),
                url: url.to_string(),
                value: value.into(),
                script,
                context,
                frame,
            },
            &[],
        )?;
        if matches!(reply, Reply::Done) {
            Ok(())
        } else {
            Err("Invalid cookie response".into())
        }
    }
}
#[derive(Serialize)]
enum FetchCall<'a> {
    Fetch {
        identity: Option<ServiceIdentity>,
        token: &'a str,
        request: &'a Request,
    },
}
#[derive(Serialize, Deserialize)]
enum WireRequest {
    Resource {
        identity: Option<ServiceIdentity>,
        token: String,
        request: ResourceRequest,
        #[serde(default)]
        frame: Option<u64>,
    },
    Fetch {
        #[serde(default)]
        identity: Option<ServiceIdentity>,
        token: String,
        request: Box<Request>,
    },
    CookieGet {
        #[serde(default)]
        identity: Option<ServiceIdentity>,
        token: String,
        url: String,
        script: bool,
        context: SiteContext,
        netscape: bool,
        #[serde(default)]
        frame: Option<u64>,
    },
    CookieSet {
        #[serde(default)]
        identity: Option<ServiceIdentity>,
        token: String,
        url: String,
        value: String,
        script: bool,
        context: SiteContext,
        #[serde(default)]
        frame: Option<u64>,
    },
    FrameDetach {
        #[serde(default)]
        identity: Option<ServiceIdentity>,
        token: String,
        frame: u64,
    },
}
#[derive(Serialize, Deserialize)]
enum Reply {
    Resource,
    Response(Response),
    Cookie(String),
    Done,
    Error(String),
    /// A terminal inherited-channel rejection, acknowledged by closing the client.
    Rejected(String),
}
fn write_packet<T: Serialize>(
    stream: &mut impl Write,
    value: &T,
    body: &[u8],
) -> Result<(), String> {
    let header = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if header.len() > MAX_HEADER || body.len() > MAX_BODY {
        return Err("Oversized broker packet".into());
    };
    stream
        .write_all(b"WGNB")
        .and_then(|_| stream.write_all(&(header.len() as u32).to_le_bytes()))
        .and_then(|_| stream.write_all(&(body.len() as u32).to_le_bytes()))
        .and_then(|_| stream.write_all(&header))
        .and_then(|_| stream.write_all(body))
        .map_err(|e| e.to_string())
}
fn read_header<T: for<'de> Deserialize<'de>>(stream: &mut impl Read) -> Result<(T, usize), String> {
    read_header_prefix(stream, None)
}
fn read_header_prefix<T: for<'de> Deserialize<'de>>(
    stream: &mut impl Read,
    first: Option<u8>,
) -> Result<(T, usize), String> {
    let mut fixed = [0; 12];
    if let Some(first) = first {
        fixed[0] = first;
        stream
            .read_exact(&mut fixed[1..])
            .map_err(|error| error.to_string())?;
    } else {
        stream
            .read_exact(&mut fixed)
            .map_err(|error| error.to_string())?;
    }
    let len = u32::from_le_bytes(fixed[4..8].try_into().unwrap()) as usize;
    let bytes = u32::from_le_bytes(fixed[8..12].try_into().unwrap()) as usize;
    if &fixed[..4] != b"WGNB" || len == 0 || len > MAX_HEADER || bytes > MAX_BODY {
        return Err("Invalid broker packet".into());
    };
    let mut header = vec![0; len];
    stream.read_exact(&mut header).map_err(|e| e.to_string())?;
    Ok((
        serde_json::from_slice(&header).map_err(|e| e.to_string())?,
        bytes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn terminal_rejection_survives_a_delayed_named_pipe_reader() {
        let (server, mut client) = wega_platform::ipc::Channel::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let control = Arc::new(server.try_clone().unwrap());
        let task = std::thread::spawn(move || {
            let _shutdown = ChannelShutdown(control);
            reject_inherited_request(
                &mut Connection::Inherited(server),
                "Broker endpoint/session mismatch".into(),
            );
        });
        // Immediate DisconnectNamedPipe loses the queued reply while the reader waits.
        std::thread::sleep(Duration::from_millis(100));
        let (reply, length): (Reply, usize) = read_header(&mut client).unwrap();
        assert_eq!(length, 0);
        assert!(
            matches!(reply, Reply::Rejected(error) if error.contains("endpoint/session mismatch"))
        );
        drop(client);
        task.join().unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn request_errors_preserve_the_inherited_channel() {
        let (mut server, client) = wega_platform::ipc::Channel::pair().unwrap();
        let (finished, finish) = mpsc::channel();
        server
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        server
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let task = std::thread::spawn(move || {
            let _: (WireRequest, usize) = read_header(&mut server).unwrap();
            write_packet(&mut server, &Reply::Error("Request denied".into()), &[]).unwrap();
            let _: (WireRequest, usize) = read_header(&mut server).unwrap();
            write_packet(&mut server, &Reply::Done, &[]).unwrap();
            finish.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        let remote = Remote::inherited(
            vec![client],
            "a".repeat(64),
            ServiceIdentity {
                service: ServiceSessionId([1; 16]),
                partition: PartitionId([2; 16]),
            },
        )
        .unwrap();
        let url = Url::parse("https://channel.example/").unwrap();
        assert_eq!(
            remote.cookie_set(&url, "first=denied", true).unwrap_err(),
            "Request denied"
        );
        remote.cookie_set(&url, "second=accepted", true).unwrap();
        finished.send(()).unwrap();
        task.join().unwrap();
    }

    #[test]
    fn server_controlled_hsts_durations_and_entry_counts_are_bounded() {
        let mut policy = HstsPolicy::default();
        policy.update("huge.example", &format!("max-age={}", u64::MAX));
        assert!(policy.should_upgrade("huge.example"));
        assert!(
            policy.entries["huge.example"]
                .expires_at
                .saturating_duration_since(Instant::now())
                <= Duration::from_secs(365 * 24 * 60 * 60)
        );
        for index in 0..4200 {
            policy.update(&format!("{index}.example"), "max-age=100");
        }
        assert!(policy.entries.len() <= 4096);
    }
    #[test]
    fn bound_services_reject_missing_cross_partition_and_revoked_capabilities() {
        let broker = Broker::new().unwrap();
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let first = broker
            .open_bound_session(a.path().into(), Policy::default())
            .unwrap();
        let second = broker
            .open_bound_session(a.path().join("."), Policy::default())
            .unwrap();
        let other = broker
            .open_bound_session(b.path().into(), Policy::default())
            .unwrap();
        assert_eq!(first.identity().partition, second.identity().partition);
        assert_ne!(first.identity().service, second.identity().service);
        assert_ne!(first.identity().partition, other.identity().partition);
        let (address, token) = first.endpoint();
        let url = Url::parse("https://example.test/").unwrap();
        assert!(
            Remote::new(&address, token.clone())
                .unwrap()
                .cookie_get(&url, true)
                .is_err()
        );
        assert!(
            Remote::bound(&address, token.clone(), second.identity())
                .unwrap()
                .cookie_set(&url, "bad=1", true)
                .is_err()
        );
        let wrong = ServiceIdentity {
            partition: other.identity().partition,
            ..first.identity()
        };
        assert!(
            Remote::bound(&address, token.clone(), wrong)
                .unwrap()
                .cookie_set(&url, "bad=2", true)
                .is_err()
        );
        first.begin_navigation(&url);
        second.begin_navigation(&url);
        first.session.navigation.lock().unwrap().committed = Some(url.clone());
        second.session.navigation.lock().unwrap().committed = Some(url.clone());
        let remote = Remote::bound(&address, token, first.identity()).unwrap();
        remote.cookie_set(&url, "allowed=1; Path=/", true).unwrap();
        assert_eq!(remote.cookie_get(&url, true).unwrap(), "allowed=1");
        let inflight = first.session.clone(); // Jobs can retain Arc<Session> after the page closes.
        first.revoke();
        assert!(remote.cookie_get(&url, true).is_err());
        assert!(first.download_cookies(&url).is_err());
        assert!(inflight.revoked.load(Ordering::Acquire));
        let (address, token) = second.endpoint();
        assert_eq!(
            Remote::bound(&address, token, second.identity())
                .unwrap()
                .cookie_get(&url, true)
                .unwrap(),
            "allowed=1"
        );
    }

    #[test]
    fn only_browser_approved_observed_navigation_can_supply_a_native_principal() {
        // Exercise real transport; page-supplied origin/top_level do not select native authority.
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let url = Url::parse(&format!("http://{}/page", server.local_addr().unwrap())).unwrap();
        let address = server.local_addr().unwrap();
        let serving = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            for _ in 0..2 {
                let mut stream = loop {
                    match server.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                std::time::Instant::now() < deadline,
                                "Navigation fixture deadline"
                            );
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("Navigation fixture: {error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    header.push(byte[0]);
                    assert!(header.len() < 4096);
                }
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi").unwrap();
            }
        });
        let broker = Broker::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let session = broker
            .open_bound_session(
                dir.path().into(),
                Policy {
                    allow_loopback: true,
                    ..Policy::default()
                },
            )
            .unwrap();
        let (endpoint, token) = session.endpoint();
        let remote = Remote::bound(&endpoint, token, session.identity()).unwrap();
        let mut request = Request::get(&url, 4096);
        request.origin = "https://forged.test".into();
        assert!(remote.fetch(&request).is_err());
        assert_eq!(
            session.take_committed_principal(Some(url.as_str())).origin,
            Origin::Opaque
        );
        session.begin_navigation(&url);
        remote.fetch(&request).unwrap();
        assert_eq!(
            session
                .take_committed_principal(Some("https://forged.test/"))
                .origin,
            Origin::Opaque
        );
        session.begin_navigation(&url);
        remote.fetch(&request).unwrap();
        assert_eq!(
            session.take_committed_principal(Some(url.as_str())).origin,
            Origin::Tuple(format!("http://{address}"))
        );
        assert_eq!(
            session.take_committed_principal(Some(url.as_str())).origin,
            Origin::Opaque,
            "Receipt is consumed once"
        );
        let mut fragment = url.clone();
        fragment.set_fragment(Some("section"));
        session.begin_navigation(&fragment);
        assert_eq!(
            session
                .take_committed_principal(Some(fragment.as_str()))
                .origin,
            principal(&url).origin
        );
        serving.join().unwrap();
    }
    #[test]
    fn a_top_level_post_carries_the_brokers_initiator_and_not_the_workers_claim() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let target = Url::parse(&format!("http://{}/save", server.local_addr().unwrap())).unwrap();
        // The target sends the post through a second hop, like a hostile open redirect.
        let hop = target.join("/hop").unwrap();
        let serving = std::thread::spawn(move || {
            let mut heads = Vec::new();
            for _ in 0..3 {
                let mut stream = server.accept().unwrap().0;
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                heads.push(String::from_utf8(head).unwrap().to_ascii_lowercase());
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
            heads
        });
        let profile = tempfile::tempdir().unwrap();
        let session = Broker::new()
            .unwrap()
            .open_bound_session(
                profile.path().into(),
                Policy {
                    allow_loopback: true,
                    ..Policy::default()
                },
            )
            .unwrap();
        let (endpoint, token) = session.endpoint();
        let remote = Remote::bound(&endpoint, token, session.identity()).unwrap();
        let mut request = Request::get(&target, 4096);
        request.method = "POST".into();
        request.redirect = "manual".into();
        // The worker claims to be the target itself.
        request.initiator = Some(target.clone());

        session.begin_navigation(&target);
        assert!(
            remote.fetch(&request).is_err(),
            "A browser-started load has no document to submit a form"
        );
        let page = Url::parse("https://page.test/form").unwrap();
        session.session.navigation.lock().unwrap().last = Some(page.clone());
        session.begin_navigation(&target);
        remote.fetch(&request).unwrap();

        // Reloading the answer keeps page.test as the sender, not the target itself.
        assert!(
            session
                .take_committed_principal(Some(target.as_str()))
                .top_level_site
                .is_some()
        );
        session.begin_resubmission(&target);
        remote.fetch(&request).unwrap();

        // page.test -> other.test -> target: the third party's redirect hides the origin.
        session.session.navigation.lock().unwrap().last = Some(page);
        session.begin_navigation(&Url::parse("https://other.test/").unwrap());
        session
            .session
            .navigation
            .lock()
            .unwrap()
            .allowed
            .push(hop.clone());
        request.url = hop.to_string();
        remote.fetch(&request).unwrap();

        let heads = serving.join().unwrap();
        assert!(
            heads[0].contains("origin: https://page.test\r\n"),
            "{}",
            heads[0]
        );
        assert!(
            heads[1].contains("origin: https://page.test\r\n"),
            "{}",
            heads[1]
        );
        assert!(heads[2].contains("origin: null\r\n"), "{}", heads[2]);
    }
    #[test]
    fn capabilities_partition_profiles_share_live_cookies_and_track_policy() {
        let broker = Broker::new().unwrap();
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let first = broker
            .open_session(a.path().into(), Policy::default())
            .unwrap();
        let second = broker
            .open_session(a.path().into(), Policy::default())
            .unwrap();
        let other = broker
            .open_session(b.path().into(), Policy::default())
            .unwrap();
        let remote = |session: &SessionHandle| {
            let (addr, token) = session.endpoint();
            Remote::new(&addr, token).unwrap()
        };
        let url = Url::parse("https://example.test/").unwrap();
        remote(&first)
            .cookie_set(&url, "shared=yes; Path=/", true)
            .unwrap();
        assert_eq!(
            remote(&second).cookie_get(&url, true).unwrap(),
            "shared=yes"
        );
        assert_eq!(remote(&other).cookie_get(&url, true).unwrap(), "");
        first.set_policy(Policy {
            offline: true,
            ..Default::default()
        });
        assert_eq!(remote(&first).cookie_get(&url, true).unwrap(), "shared=yes");
        remote(&first)
            .cookie_set(&url, "offline=kept; Path=/", true)
            .unwrap();
        assert!(
            remote(&first)
                .cookie_get(&url, true)
                .unwrap()
                .contains("offline=kept")
        );
        assert_eq!(remote(&first).cookie_get(&url, false).unwrap(), "");
        let (addr, token) = second.endpoint();
        let revoked = Remote::new(&addr, token).unwrap();
        drop(second);
        assert!(revoked.cookie_get(&url, true).is_err());
        assert!(Remote::new("203.0.113.1:1234", "0".repeat(64)).is_err());
    }
    #[test]
    fn cache_requires_explicit_public_freshness_and_retains_response_limits() {
        let mut cache = Cache::default();
        let mut response = Response {
            url: "https://example.test/a".into(),
            status: 200,
            headers: vec![("cache-control".into(), "public, max-age=60".into())],
            redirected: false,
            body: vec![7; 64],
        };
        cache.insert("a".into(), &response);
        assert!(cache.get("a", 32).is_err());
        assert_eq!(cache.get("a", 64).unwrap().unwrap().body.len(), 64);
        response
            .headers
            .push(("set-cookie".into(), "secret=yes".into()));
        cache.insert("b".into(), &response);
        assert!(cache.get("b", 64).unwrap().is_none());
        response.headers = vec![("cache-control".into(), "private, max-age=60".into())];
        cache.insert("c".into(), &response);
        assert!(cache.get("c", 64).unwrap().is_none());
        response.headers = vec![("cache-control".into(), "public, max-age=60".into())];
        response.body.clear();
        for i in 0..300 {
            cache.insert(i.to_string(), &response)
        }
        assert!(cache.entries.len() <= 128);
    }
}

pub mod document;
