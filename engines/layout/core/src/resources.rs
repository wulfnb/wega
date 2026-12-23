//! Resources and control state supplied by the single document owner.
//! Fetch authorization and document lifecycle remain embedding-browser policy.
use crate::LayoutBox;
use crate::StyleCache;
pub use parley::FontContext;
use wega_css_parser::StyleSheet;
use wega_dom::{DocumentView, MutationClock, input::FocusState};
pub trait NativeResources: DocumentView + MutationClock + FocusState {
    fn native_state_generation(&self) -> u64 {
        0
    }
    fn native_generations(&self) -> (u64, u64);
    /// Counters for the DOM tree and for the live values of form controls.
    fn native_epochs(&self) -> (u64, u64) {
        (self.mutation_epoch().as_u64(), 0)
    }
    /// Mark the styles in `cache` that changes of the DOM tree since `epoch`, and of the hovered,
    /// focused and active elements, affect.
    fn invalidate_styles(&self, _epoch: u64, cache: &mut StyleCache) {
        cache.clear();
    }
    fn native_fonts(&self) -> std::sync::Arc<std::sync::Mutex<FontContext>>;
    fn native_stylesheets(
        &self,
        allow_inline: &dyn Fn(Option<&str>, &str) -> bool,
    ) -> Vec<StyleSheet>;
    fn native_images(&mut self, root: &mut LayoutBox);
    fn prepare_controls(&mut self);
    fn sync_controls(&self, root: &mut LayoutBox);
    fn decorate_controls(&self, root: &mut LayoutBox);
}
