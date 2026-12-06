//! The CSSOM rule tree: a stylesheet's rules as `document.styleSheets` exposes them, with
//! `cssText` serialized as Stylo serializes it and `insertRule()`/`deleteRule()` with
//! Stylo's errors.
//!
//! Ported from Stylo `stylesheets/{mod,rule_parser,rule_list,style_rule,media_rule,
//! supports_rule,container_rule,import_rule,namespace_rule,layer_rule,keyframes_rule,
//! nested_declarations_rule}.rs` (MPL-2.0). Selectors, media lists and container conditions
//! are serialized by the [`Context`]; declaration blocks by `wega-css-parser`'s
//! [`DeclarationBlock`] with the context's value engine. `@font-face`, `@property` and
//! `@font-feature-values` descriptors are parsed by their own modules; a rule with a value
//! those do not port (math functions and the like) is kept as [`CssRule::Unported`], so a
//! caller can tell when to fall back.
#![forbid(unsafe_code)]

mod cascade;
mod font_face;
mod font_feature_values;
mod keyframes;
mod parser;
mod property_rule;
mod property_value;

pub use font_face::FontFace;
pub use font_feature_values::FontFeatureValues;
pub use keyframes::Keyframe;
pub use property_rule::PropertyRule;
use wega_css_parser::{DeclarationBlock, ValueEngine};
use wega_css_supports::Condition;

/// What the rule tree asks the style engine.
pub trait Context {
    /// The value engine for declaration blocks.
    fn values(&self) -> &dyn ValueEngine;
    /// A style rule's selector list, serialized, or `None` if invalid. `nested` for a rule
    /// nested in a style rule (relative selectors); `namespaces` holds the sheet's
    /// `@namespace` declarations so far.
    fn selectors(&self, text: &str, nested: bool, namespaces: &Namespaces) -> Option<String>;
    /// A media query list, serialized (invalid queries become `not all`).
    fn media_list(&self, text: &str) -> String;
    /// An `@container` prelude, serialized, or `None` if invalid.
    fn container_condition(&self, text: &str) -> Option<String>;
}

/// The `@namespace` declarations of a sheet: the default namespace and prefixes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Namespaces {
    pub default: Option<String>,
    pub prefixes: Vec<(String, String)>,
}

/// The layer of an `@import`.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportLayer {
    None,
    Anonymous,
    Named(String),
}

/// A CSS rule.
#[derive(Debug, Clone)]
pub enum CssRule {
    Style {
        selectors: String,
        block: DeclarationBlock,
        rules: Vec<CssRule>,
        /// Where the selector starts (line from 0, column from 1), as Stylo records it.
        location: cssparser::SourceLocation,
        /// The block's text as written, for the native cascade, which parses declarations
        /// with its own grammar (see [`StyleSheet::cascade`]).
        source: String,
    },
    NestedDeclarations(DeclarationBlock),
    Media {
        media: String,
        rules: Vec<CssRule>,
    },
    Supports {
        condition: Condition,
        rules: Vec<CssRule>,
    },
    Container {
        condition: String,
        rules: Vec<CssRule>,
    },
    LayerBlock {
        name: Option<String>,
        rules: Vec<CssRule>,
    },
    LayerStatement(Vec<String>),
    Import {
        url: String,
        layer: ImportLayer,
        supports: Option<Condition>,
        media: String,
    },
    Namespace {
        prefix: Option<String>,
        url: String,
    },
    Keyframes {
        name: String,
        keyframes: Vec<Keyframe>,
    },
    FontFace(FontFace),
    FontFeatureValues(FontFeatureValues),
    Property(PropertyRule),
    /// A rule this crate does not serialize yet, with its CSSOM type and source text.
    Unported {
        rule_type: u16,
        text: String,
    },
}

/// Errors of CSSOM rule mutations, as `DOMException` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssomError {
    Syntax,
    IndexSize,
    HierarchyRequest,
    InvalidState,
}

impl CssomError {
    pub fn dom_exception_name(self) -> &'static str {
        match self {
            CssomError::Syntax => "SyntaxError",
            CssomError::IndexSize => "IndexSizeError",
            CssomError::HierarchyRequest => "HierarchyRequestError",
            CssomError::InvalidState => "InvalidStateError",
        }
    }
}

fn url_css(url: &str) -> String {
    let mut out = String::from("url(");
    let _ = cssparser::serialize_string(url, &mut out);
    out.push(')');
    out
}

fn ident_css(ident: &str) -> String {
    let mut out = String::new();
    let _ = cssparser::serialize_identifier(ident, &mut out);
    out
}

/// A rule list as a block (Stylo `CssRules::to_css_block_without_opening`).
fn block_css(rules: &[CssRule], cx: &dyn Context, out: &mut String) {
    for rule in rules {
        if matches!(rule, CssRule::NestedDeclarations(block) if block.is_empty()) {
            continue;
        }
        out.push_str("\n  ");
        out.push_str(&rule.to_css(cx));
    }
    out.push_str("\n}");
}

impl CssRule {
    /// The CSSOM `CSSRule.type` (Stylo `CssRuleType`).
    pub fn rule_type(&self) -> u16 {
        match self {
            CssRule::Style { .. } => 1,
            CssRule::Import { .. } => 3,
            CssRule::Media { .. } => 4,
            CssRule::FontFace(_) => 5,
            CssRule::Keyframes { .. } => 7,
            CssRule::Namespace { .. } => 10,
            CssRule::Supports { .. } => 12,
            CssRule::FontFeatureValues(_) => 14,
            CssRule::LayerBlock { .. } => 16,
            CssRule::LayerStatement(_) => 17,
            CssRule::Container { .. } => 18,
            CssRule::Property(_) => 20,
            CssRule::NestedDeclarations(_) => 24,
            CssRule::Unported { rule_type, .. } => *rule_type,
        }
    }

    /// Whether the rule or one nested in it is [`CssRule::Unported`].
    pub fn is_unported(&self) -> bool {
        match self {
            CssRule::Unported { .. } => true,
            CssRule::Style { rules, .. }
            | CssRule::Media { rules, .. }
            | CssRule::Supports { rules, .. }
            | CssRule::Container { rules, .. }
            | CssRule::LayerBlock { rules, .. } => rules.iter().any(CssRule::is_unported),
            _ => false,
        }
    }

    /// `cssText`, as Stylo serializes the rule.
    pub fn to_css(&self, cx: &dyn Context) -> String {
        let engine = cx.values();
        let mut out = String::new();
        match self {
            CssRule::Style {
                selectors,
                block,
                rules,
                ..
            } => {
                out.push_str(selectors);
                out.push_str(" {");
                let has_declarations = !block.is_empty();
                if !rules.is_empty() {
                    if has_declarations {
                        out.push_str("\n  ");
                        out.push_str(&block.to_css(engine));
                    }
                    block_css(rules, cx, &mut out);
                    return out;
                }
                if has_declarations {
                    out.push(' ');
                    out.push_str(&block.to_css(engine));
                }
                out.push_str(" }");
            }
            CssRule::NestedDeclarations(block) => out.push_str(&block.to_css(engine)),
            CssRule::Media { media, rules } => {
                out.push_str("@media ");
                out.push_str(media);
                out.push_str(" {");
                block_css(rules, cx, &mut out);
            }
            CssRule::Supports { condition, rules } => {
                out.push_str("@supports ");
                out.push_str(&condition.to_css());
                out.push_str(" {");
                block_css(rules, cx, &mut out);
            }
            CssRule::Container { condition, rules } => {
                out.push_str("@container ");
                out.push_str(condition);
                out.push_str(" {");
                block_css(rules, cx, &mut out);
            }
            CssRule::LayerBlock { name, rules } => {
                out.push_str("@layer");
                if let Some(name) = name {
                    out.push(' ');
                    out.push_str(name);
                }
                out.push_str(" {");
                block_css(rules, cx, &mut out);
            }
            CssRule::LayerStatement(names) => {
                out.push_str("@layer ");
                out.push_str(&names.join(", "));
                out.push(';');
            }
            CssRule::Import {
                url,
                layer,
                supports,
                media,
            } => {
                out.push_str("@import ");
                out.push_str(&url_css(url));
                match layer {
                    ImportLayer::None => {}
                    ImportLayer::Anonymous => out.push_str(" layer"),
                    ImportLayer::Named(name) => {
                        out.push_str(" layer(");
                        out.push_str(name);
                        out.push(')');
                    }
                }
                if let Some(condition) = supports {
                    out.push_str(" supports(");
                    out.push_str(&condition.to_css());
                    out.push(')');
                }
                if !media.is_empty() {
                    out.push(' ');
                    out.push_str(media);
                }
                out.push(';');
            }
            CssRule::Namespace { prefix, url } => {
                out.push_str("@namespace ");
                if let Some(prefix) = prefix {
                    out.push_str(&ident_css(prefix));
                    out.push(' ');
                }
                out.push_str(&url_css(url));
                out.push(';');
            }
            CssRule::Keyframes { name, keyframes } => {
                out.push_str("@keyframes ");
                out.push_str(name);
                out.push_str(" {");
                for keyframe in keyframes {
                    out.push('\n');
                    out.push_str(&keyframe.to_css(engine));
                }
                out.push_str("\n}");
            }
            CssRule::FontFace(rule) => out.push_str(&rule.to_css()),
            CssRule::FontFeatureValues(rule) => out.push_str(&rule.to_css()),
            CssRule::Property(rule) => out.push_str(&rule.to_css()),
            CssRule::Unported { text, .. } => out.push_str(text),
        }
        out
    }
}

/// A stylesheet's rule tree.
#[derive(Debug, Clone, Default)]
pub struct StyleSheet {
    pub rules: Vec<CssRule>,
    /// The `@namespace` declarations, for selectors parsed later (`insertRule`).
    pub namespaces: Namespaces,
}

impl StyleSheet {
    /// Parse a stylesheet's text (invalid rules are dropped).
    pub fn parse(css: &str, cx: &dyn Context) -> StyleSheet {
        parser::parse_sheet(css, cx)
    }

    /// The [`CssRule::Import`] rules that apply to the sheet `css`.
    pub fn imports(css: &str, cx: &dyn Context) -> Vec<CssRule> {
        parser::imports(css, cx)
    }

    /// Whether any rule is [`CssRule::Unported`].
    pub fn is_unported(&self) -> bool {
        self.rules.iter().any(CssRule::is_unported)
    }

    /// `insertRule(rule, index)` on the top-level rule list.
    pub fn insert_rule(
        &mut self,
        rule: &str,
        index: usize,
        cx: &dyn Context,
    ) -> Result<usize, CssomError> {
        if index > self.rules.len() {
            return Err(CssomError::IndexSize);
        }
        // As in Stylo, an inserted `@namespace` does not apply to rules inserted later: the
        // namespaces are those of the parsed sheet.
        let rule = parser::parse_for_insert(rule, &self.rules, index, &self.namespaces, cx)?;
        self.rules.insert(index, rule);
        Ok(index)
    }

    /// `deleteRule(index)` on the top-level rule list.
    pub fn delete_rule(&mut self, index: usize) -> Result<(), CssomError> {
        let Some(rule) = self.rules.get(index) else {
            return Err(CssomError::IndexSize);
        };
        let only_namespaces_or_imports = self
            .rules
            .iter()
            .all(|r| matches!(r, CssRule::Namespace { .. } | CssRule::Import { .. }));
        if matches!(rule, CssRule::Namespace { .. }) && !only_namespaces_or_imports {
            return Err(CssomError::InvalidState);
        }
        self.rules.remove(index);
        Ok(())
    }

    /// The whole sheet's text: every rule's `cssText` on its own line.
    pub fn to_css(&self, cx: &dyn Context) -> String {
        self.rules
            .iter()
            .map(|r| r.to_css(cx))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
