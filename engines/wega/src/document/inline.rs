//! Inline CSSOM (`element.style`) on Wega's declaration block, against the authoritative
//! `style` attribute.
use super::*;
use html5ever::{LocalName, ns};
use wega_css_native_values::Native;
use wega_css_parser::{DeclarationBlock, properties_table::canonical_property};
use wega_dom::style::StyleError;
impl WegaDocument {
    /// The `style` attribute as a CSSOM declaration block.
    pub(super) fn inline_block(&self, style_attr: &str) -> DeclarationBlock {
        DeclarationBlock::parse(style_attr, &Native)
    }

    /// The canonical CSSOM serialization of a `style` attribute string
    /// (`CSSStyleDeclaration.cssText` getter).
    pub fn style_attr_serialize(&self, style_attr: &str) -> String {
        self.inline_block(style_attr).to_css(&Native)
    }

    /// The canonical serialization of `property`'s value in a `style` attribute
    /// string (`CSSStyleDeclaration.getPropertyValue()`). Handles shorthands.
    /// Returns an empty string if the property is not set or not recognised.
    pub fn style_attr_get_property(&self, style_attr: &str, property: &str) -> String {
        self.inline_block(style_attr)
            .property_value(property, &Native)
    }

    /// Set `property` to `value` in a `style` attribute string
    /// (`CSSStyleDeclaration.setProperty()`), expanding shorthands.
    ///
    /// Returns the new (canonically serialized) style attribute, or `None` if
    /// the declaration was invalid (in which case the style is unchanged, per
    /// CSSOM). An empty `value` removes the property.
    pub fn style_attr_set_property(
        &self,
        style_attr: &str,
        property: &str,
        value: &str,
        important: bool,
    ) -> Option<String> {
        let mut block = self.inline_block(style_attr);
        if !value.trim().is_empty() && !block.set_property(property, value, important, &Native) {
            canonical_property(property)?;
            // An invalid value, unless it equals the current one.
            let unchanged = block.property_value(property, &Native);
            if unchanged.is_empty() {
                return None;
            }
        } else if value.trim().is_empty() {
            block.remove_property(property, &Native);
        }
        Some(block.to_css(&Native))
    }

    /// Remove `property` from a `style` attribute string
    /// (`CSSStyleDeclaration.removeProperty()`), removing all longhands if it
    /// is a shorthand.
    ///
    /// Returns the new (canonically serialized) style attribute and the removed
    /// property's previous serialized value.
    pub fn style_attr_remove_property(
        &self,
        style_attr: &str,
        property: &str,
    ) -> Option<(String, String)> {
        canonical_property(property)?;
        let mut block = self.inline_block(style_attr);
        let removed = block.remove_property(property, &Native);
        Some((block.to_css(&Native), removed))
    }

    /// Evaluate a `@supports` condition (e.g. `(display: grid)`,
    /// `selector(:hover)`) or a bare declaration (e.g. `display: grid`), as
    /// used by the CSSOM `CSS.supports(conditionText)` API. Returns `false`
    /// for unparseable conditions.
    pub fn css_supports_condition(&self, condition: &str) -> bool {
        wega_css_supports::supports(condition, &Supports)
    }

    pub fn set_inline_property(
        &mut self,
        key: NodeKey,
        property: &str,
        value: &str,
        important: bool,
    ) -> Result<bool, MutationError> {
        let current = self.node(key).ok_or(MutationError::Stale(key))?;
        if current.element_name().is_none() {
            return Err(MutationError::NotElement(key));
        }
        // Work on the element's block and write it back through the `style` attribute,
        // which keeps the attribute and the block in step and invalidates the element.
        // Unknown properties and invalid values (including ones carrying `!important`)
        // leave the block unchanged.
        let mut block = self.inline_block(current.attr("style").unwrap_or_default());
        if !block.set_property(property, value, important, &Native) {
            return Ok(false);
        }
        let css = block.to_css(&Native);
        self.mutate().set_attribute(
            key,
            QualName::new(None, ns!(), LocalName::from("style")),
            &css,
        )?;
        Ok(true)
    }

    /// `CSSStyleDeclaration.length` and `item()`: the inline block's longhands in order.
    pub fn inline_property_names(&self, key: NodeKey) -> Result<Vec<String>, StyleError> {
        Ok(self
            .inline_block(self.style_attribute(key)?)
            .property_names()
            .map(str::to_owned)
            .collect())
    }

    /// `CSSStyleDeclaration.getPropertyPriority()`.
    pub fn inline_priority(
        &self,
        key: NodeKey,
        property: &str,
    ) -> Result<&'static str, StyleError> {
        Ok(self
            .inline_block(self.style_attribute(key)?)
            .property_priority(property))
    }

    fn style_attribute(&self, key: NodeKey) -> Result<&str, StyleError> {
        let node = self.node(key).ok_or(StyleError::Stale(key))?;
        if node.element_name().is_none() {
            return Err(StyleError::NotElement(key));
        }
        Ok(node.attr("style").unwrap_or_default())
    }
    pub fn inline_style(&self, key: NodeKey, out: &mut String) -> Result<(), StyleError> {
        out.push_str(&self.style_attr_serialize(self.style_attribute(key)?));
        Ok(())
    }
    pub fn inline_property(
        &self,
        key: NodeKey,
        property: &str,
        out: &mut String,
    ) -> Result<(), StyleError> {
        out.push_str(&self.style_attr_get_property(self.style_attribute(key)?, property));
        Ok(())
    }
    pub fn supports_condition(&self, condition: &str) -> bool {
        wega_css_supports::supports(condition, &PageSupports)
    }
    pub fn supports_declaration(&self, property: &str, value: &str) -> bool {
        if !has_effect(property) {
            return false;
        }
        self.style_attr_set_property("", property, value, false)
            .is_some_and(|s| !s.is_empty())
    }
}

/// Whether a property that parses also does something. Those listed here are kept as
/// declarations for CSSOM, but style, layout and paint ignore them; a page asking about
/// them must get `false` so that it uses its fallback.
fn has_effect(property: &str) -> bool {
    let name = property.trim().to_ascii_lowercase();
    let name = name.strip_prefix("-webkit-").unwrap_or(&name);
    !(name.starts_with("transition")
        || name.starts_with("animation")
        || name.starts_with("container")
        || name.starts_with("column-rule")
        || matches!(
            name,
            "columns"
                | "column-count"
                | "column-width"
                | "column-span"
                | "column-fill"
                | "backdrop-filter"
                | "mix-blend-mode"
                | "view-transition-name"
        ))
}

/// [`Supports`], answering for what the engine renders and not only what it parses.
struct PageSupports;

impl wega_css_supports::SupportsContext for PageSupports {
    fn declaration(&self, property: &str, value: &str) -> bool {
        has_effect(property) && Supports.declaration(property, value)
    }
    fn selector(&self, selector: &str) -> bool {
        Supports.selector(selector)
    }
}

/// What the grammar accepts: declarations validate as they would in a
/// style attribute, and `selector()` takes one complex selector.
pub(super) struct Supports;

impl wega_css_supports::SupportsContext for Supports {
    fn declaration(&self, property: &str, value: &str) -> bool {
        // A custom property takes any value without a top-level `;`.
        if property.starts_with("--") {
            let mut parser = cssparser::Parser::new(value);
            while let Ok(token) = parser.next() {
                if matches!(token, cssparser::Token::Semicolon) {
                    return false;
                }
            }
            return true;
        }
        DeclarationBlock::parse("", &Native).set_property(property, value, false, &Native)
    }
    fn selector(&self, selector: &str) -> bool {
        wega_css_selectors::supports_selector(selector)
    }
}

#[cfg(test)]
#[path = "inline_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "inline_shorthand_tests.rs"]
mod shorthand_tests;

#[cfg(test)]
#[path = "inline_supports_tests.rs"]
mod supports_tests;

#[cfg(test)]
#[path = "media_queries_tests.rs"]
mod media_queries_tests;
