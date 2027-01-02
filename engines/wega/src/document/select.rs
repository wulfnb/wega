//! Which `<option>`s of a `<select>` are selected (HTML §4.10.7 "selectedness").
use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Selects {
    /// Selects where script chose nothing at all (`selectedIndex = -1`), with the options they
    /// had then: a list that changes afterwards gets its default choice again.
    empty: HashMap<NodeKey, Vec<NodeKey>>,
    /// The selected options by select, with the epoch of the document they were found in.
    known: RefCell<HashMap<NodeKey, Known>>,
}
type Known = (MutationEpoch, Arc<HashSet<NodeKey>>);
impl Selects {
    pub(super) fn retain(&mut self, exists: impl Fn(NodeKey) -> bool) {
        self.empty.retain(|key, _| exists(*key));
        self.known.get_mut().retain(|key, _| exists(*key));
    }
}

impl WegaDocument {
    pub(super) fn is(&self, key: NodeKey, tag: &str) -> bool {
        let name = self.node(key).and_then(NodeView::element_name);
        name.is_some_and(|name| name.local == tag)
    }
    /// The select that an option belongs to: its parent, or the parent of its `<optgroup>`.
    pub fn select_of(&self, option: NodeKey) -> Option<NodeKey> {
        let parent = self.node(option)?.parent()?;
        let select = if self.is(parent, "optgroup") {
            self.node(parent)?.parent()?
        } else {
            parent
        };
        self.is(select, "select").then_some(select)
    }
    pub fn options_of(&self, select: NodeKey) -> Vec<NodeKey> {
        let children = |key| self.node(key).into_iter().flat_map(NodeView::children);
        let mut options = Vec::new();
        for child in children(select) {
            if self.is(child, "optgroup") {
                options.extend(children(child).filter(|key| self.is(*key, "option")));
            } else if self.is(child, "option") {
                options.push(child);
            }
        }
        options
    }
    pub fn option_disabled(&self, option: NodeKey) -> bool {
        let disabled = |key| self.node(key).is_some_and(|n| n.attr("disabled").is_some());
        let group = self.node(option).and_then(NodeView::parent);
        disabled(option) || group.is_some_and(|key| self.is(key, "optgroup") && disabled(key))
    }
    /// What script or the user chose, or the `selected` attribute until then.
    fn option_marked(&self, option: NodeKey) -> bool {
        let attribute = || {
            self.node(option)
                .is_some_and(|n| n.attr("selected").is_some())
        };
        self.checked.get(&option).copied().unwrap_or_else(attribute)
    }
    /// A drop-down list shows one option and always has one; a list box may have none.
    fn is_list_box(&self, select: NodeKey) -> bool {
        self.node(select).is_some_and(|n| {
            let size = n.attr("size").and_then(|size| size.trim().parse().ok());
            n.attr("multiple").is_some() || size.unwrap_or(1) > 1
        })
    }
    fn find_selected(&self, select: NodeKey) -> HashSet<NodeKey> {
        let options = self.options_of(select);
        let marked = options
            .iter()
            .copied()
            .filter(|key| self.option_marked(*key));
        if self
            .node(select)
            .is_some_and(|n| n.attr("multiple").is_some())
        {
            return marked.collect();
        }
        let first = || {
            let none =
                self.is_list_box(select) || self.selects.empty.get(&select) == Some(&options);
            let mut enabled = options
                .iter()
                .copied()
                .filter(|key| !self.option_disabled(*key));
            enabled.next().filter(|_| !none)
        };
        marked.last().or_else(first).into_iter().collect()
    }
    pub fn option_selected(&self, option: NodeKey) -> bool {
        let Some(select) = self.select_of(option) else {
            return self.option_marked(option);
        };
        let epoch = self.mutation_epoch();
        let known = self.selects.known.borrow().get(&select).cloned();
        if let Some((_, selected)) = known.filter(|(at, _)| *at == epoch) {
            return selected.contains(&option);
        }
        let selected = Arc::new(self.find_selected(select));
        let found = selected.contains(&option);
        self.selects
            .known
            .borrow_mut()
            .insert(select, (epoch, selected));
        found
    }
    pub(super) fn select_option(&mut self, option: NodeKey, selected: bool) {
        if let Some(select) = self.select_of(option) {
            self.selects.empty.remove(&select);
            if selected
                && self
                    .node(select)
                    .is_some_and(|n| n.attr("multiple").is_none())
            {
                for other in self.options_of(select) {
                    self.checked.insert(other, false);
                }
            }
        }
        self.checked.insert(option, selected);
        self.record_external_mutation();
    }
    /// `selectedIndex = -1`, or a `value` that no option has.
    pub fn select_nothing(&mut self, select: NodeKey) {
        let options = self.options_of(select);
        for option in &options {
            self.checked.insert(*option, false);
        }
        self.selects.empty.insert(select, options);
        self.record_external_mutation();
    }
    /// A list of options that changed chooses its default again.
    pub(super) fn forget_empty_selects(&mut self) {
        let mut empty = std::mem::take(&mut self.selects.empty);
        empty.retain(|select, options| self.options_of(*select) == *options);
        self.selects.empty = empty;
    }
    /// Back to the `selected` attributes.
    pub(super) fn reset_select(&mut self, select: NodeKey) {
        for option in self.options_of(select) {
            self.checked.remove(&option);
        }
        self.selects.empty.remove(&select);
    }
    /// The option that a key moves the choice to (ArrowDown, Home, or the letter of a label).
    pub fn option_after_key(&self, select: NodeKey, key: &str) -> Option<NodeKey> {
        let mut options = self.options_of(select);
        options.retain(|key| !self.option_disabled(*key));
        let at = options.iter().position(|key| self.option_selected(*key));
        let next = match key {
            "ArrowDown" | "ArrowRight" => at.map_or(0, |at| at + 1),
            "ArrowUp" | "ArrowLeft" => at.map_or(0, |at| at.saturating_sub(1)),
            "Home" | "PageUp" => 0,
            "End" | "PageDown" => options.len().checked_sub(1)?,
            letter if letter.chars().count() == 1 && letter != " " => {
                let letter = letter.to_lowercase();
                let after = at.map_or(0, |at| at + 1);
                let starts = |index: &usize| {
                    let label = self.option_label(options[*index]).to_lowercase();
                    label.starts_with(&letter)
                };
                (after..options.len())
                    .chain(0..after.min(options.len()))
                    .find(starts)?
            }
            _ => return None,
        };
        let next = options.get(next).copied()?;
        (!self.option_selected(next)).then_some(next)
    }
    pub fn option_label(&self, option: NodeKey) -> String {
        let label = self
            .node(option)
            .and_then(|n| n.attr("label"))
            .filter(|l| !l.is_empty());
        label.map_or_else(|| self.option_text(option), str::to_owned)
    }
    /// The text of an option with its spaces collapsed.
    pub fn option_text(&self, option: NodeKey) -> String {
        let text = wega_dom::content::text_content(self, option).unwrap_or_default();
        text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
    }
    pub fn option_value(&self, option: NodeKey) -> String {
        let value = self.node(option).and_then(|n| n.attr("value"));
        value.map_or_else(|| self.option_text(option), str::to_owned)
    }
    /// The value that a text field or `<textarea>` starts with and is reset to.
    pub(super) fn default_value(&self, key: NodeKey) -> String {
        if self.is(key, "textarea") {
            return wega_dom::content::text_content(self, key).unwrap_or_default();
        }
        let value = self.node(key).and_then(|n| n.attr("value"));
        value.unwrap_or_default().to_owned()
    }
}
