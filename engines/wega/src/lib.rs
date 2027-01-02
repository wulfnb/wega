#![allow(
    clippy::get_first,
    clippy::too_many_arguments,
    clippy::let_unit_value,
    clippy::collapsible_if,
    clippy::cmp_owned,
    clippy::double_ended_iterator_last,
    clippy::manual_strip,
    clippy::manual_slice_fill
)]
//! Wega-owned DOM, V8 host and native page orchestration.
#![deny(unsafe_code)]
pub mod events;
pub use url::Url;

pub mod canvas;
mod components;
mod console;
mod cookies;
mod csp;
pub use wega_diagnostics::diagnostic_event as diagnostics;
pub mod document;
mod dom;
mod dom_host;
mod encoding;
mod event_loop;
mod frame;
mod html_report;
pub mod inspector;
pub mod media;
pub mod native_engine;
mod native_event;
mod network;
pub mod permissions;
mod script;
mod select_popup;
mod view;
pub mod webgl;
pub use native_engine::{NativeDocument, RenderingBackend};
pub mod workers;
/// The native stack of the `wega-dom` thread that owns every `View`. `MAX_LAYOUT_DEPTH` is only
/// valid for this size; tests spawn their engine threads with it.
pub const ENGINE_THREAD_STACK: usize = 8 * 1024 * 1024;
pub use dom::{DialogHandler, DocumentDialogHandler};
pub use inspector::PagePort;
pub use network::NetworkPolicy;
pub use view::frames::{FrameDescription, InspectedFrame};
pub use view::{Frame, View};
pub use view::{PageEvent, Pointer, PointerKind};
pub use wega_adapter_skia::{FrameRequest, FrameTarget, Painted, Pixels};
pub use wega_dom::layout::ViewportConfig;

#[derive(Clone, Debug)]
pub struct Limits {
    pub js_heap_bytes: usize,
    /// Hard limit for one script task; exceeding it tears the page's VM down.
    pub script_time: std::time::Duration,
    /// Tasks longer than this are reported as slow but keep running.
    pub slow_script: std::time::Duration,
    pub html_bytes: usize,
    pub resource_bytes: usize,
    pub dom_nodes: usize,
    pub dom_text_bytes: usize,
    pub max_pixels: usize,
    /// Expose the media, WebGL and capture state models to pages. They decode, render and
    /// capture nothing, so browsing leaves this off and pages see the features as missing;
    /// tests of the models turn it on.
    pub simulations: bool,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            js_heap_bytes: 128 * 1024 * 1024,
            script_time: std::time::Duration::from_secs(5),
            slow_script: std::time::Duration::from_millis(100),
            html_bytes: 4 * 1024 * 1024,
            resource_bytes: 8 * 1024 * 1024,
            dom_nodes: 30_000,
            dom_text_bytes: 16 * 1024 * 1024,
            max_pixels: 4096 * 2160,
            simulations: false,
        }
    }
}

/// Shared bounded networking; each View owns its DOM, VM and render surfaces.
pub struct Engine {
    network: network::Network,
    /// Worker state shared by all of this engine's views.
    hubs: workers::Hubs,
    limits: Limits,
}
impl Engine {
    pub fn new(
        limits: Limits,
        policy: NetworkPolicy,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::assemble(network::Network::new(policy, wake)?, limits)
    }
    /// Private tab workers delegate HTTP and cookies to the browser's shared broker.
    pub fn brokered(
        limits: Limits,
        policy: NetworkPolicy,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
        address: &str,
        token: String,
    ) -> Result<Self, String> {
        Self::with_broker(
            limits,
            policy,
            wake,
            wega_network::Remote::new(address, token)?,
        )
    }
    pub fn with_broker(
        limits: Limits,
        policy: NetworkPolicy,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
        remote: wega_network::Remote,
    ) -> Result<Self, String> {
        Self::assemble(network::Network::brokered(policy, wake, remote)?, limits)
    }
    fn assemble(network: network::Network, limits: Limits) -> Result<Self, String> {
        let hubs = workers::Hubs::new();
        network.set_interceptor(std::sync::Arc::new(hubs.service.clone()));
        Ok(Self {
            network,
            hubs,
            limits,
        })
    }
    /// Storage is always partitioned by the document's tuple origin by the host.
    pub fn with_storage_dir(mut self, path: std::path::PathBuf) -> Self {
        self.network.cookies.set_directory(path.clone());
        self.network.storage_dir = Some(path);
        self
    }
    /// Keep each view on its owning DOM thread. As required by Rusty V8, nested
    /// views on one thread must be destroyed/reset in reverse creation order.
    /// Native browser tabs each have their own worker process and DOM thread.
    pub fn create_view(&self, url: Url) -> Result<View, String> {
        View::new(
            url,
            self.network.clone(),
            self.hubs.clone(),
            self.limits.clone(),
        )
    }
    pub fn set_policy(&self, policy: NetworkPolicy) {
        *self
            .network
            .policy
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = policy;
    }
}
