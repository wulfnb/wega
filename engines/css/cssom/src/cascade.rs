//! The rule tree as the native cascade takes it ([`wega_css_parser::StyleSheet`]), so a sheet
//! is parsed once: its structure (conditions, layers, namespaces) comes from the tree, and each
//! style rule's declarations from its block text, parsed by the cascade's own declaration
//! parser as before.
//!
//! The result matches `wega_css_parser::StyleSheet::parse` on the sheet's text (see the
//! differential test in `wega`): nested style rules, `@container`, `@keyframes` and
//! `@font-feature-values` are dropped, and `@font-face` and `@import` count only at the top
//! level.
use crate::{CssRule, StyleSheet};
use wega_css_parser::{
    self as parser, FontFaceRule, ImportRule, MediaQuery, Rule, parse_media_query_list,
};

/// What the rules seen so far declare: layer order and `@property` registrations.
#[derive(Default)]
struct Cascade {
    layers: Vec<String>,
    anonymous_layers: usize,
    registered: Vec<(String, String, bool)>,
    font_faces: Vec<FontFaceRule>,
    imports: Vec<ImportRule>,
    unsupported: Vec<String>,
}

impl Cascade {
    fn layer_index(&mut self, name: &str) -> u32 {
        // A nested layer is declared after (and so ranks above) its parent.
        if let Some(i) = self.layers.iter().position(|l| l == name) {
            return i as u32;
        }
        self.layers.push(name.to_owned());
        (self.layers.len() - 1) as u32
    }

    /// The style rules of `rules`, at nesting `depth` inside the layer `layer`.
    fn rules(&mut self, rules: &[CssRule], layer: Option<&str>, depth: usize) -> Vec<Rule> {
        let qualified = |name: &str| match layer {
            Some(parent) => format!("{parent}.{name}"),
            None => name.to_owned(),
        };
        let top = depth == 0;
        let mut out = Vec::new();
        for rule in rules {
            match rule {
                CssRule::Style {
                    selectors, source, ..
                } => {
                    let Ok(selectors) = cssparser::Parser::new(selectors)
                        .parse_entirely(|p| wega_css_selectors::selector_list(p, 0))
                    else {
                        self.unsupported.push("selector".into());
                        continue;
                    };
                    out.push(Rule {
                        selectors,
                        declarations: parser::declarations(source),
                        media: Vec::new(),
                        layer: layer.map(|name| self.layer_index(name)),
                    });
                }
                CssRule::Media { media, rules } => {
                    if let Some(mut nested) = self.nested(rules, layer, depth) {
                        let queries: Vec<MediaQuery> = parse_media_query_list(media);
                        for r in &mut nested {
                            r.media.push(queries.clone());
                        }
                        out.extend(nested);
                    }
                }
                CssRule::Supports { condition, rules } => {
                    // A condition the cascade cannot parse drops the rule unread.
                    let Some(holds) = parser::supports_condition_holds(&condition.to_css()) else {
                        continue;
                    };
                    // Layers inside a false condition still take their place in the order.
                    if let Some(nested) = self.nested(rules, layer, depth)
                        && holds
                    {
                        out.extend(nested);
                    }
                }
                CssRule::LayerBlock { name, rules } => {
                    if depth >= 32 {
                        continue;
                    }
                    let name = match name {
                        Some(name) => qualified(name),
                        None => {
                            self.anonymous_layers += 1;
                            qualified(&format!("\u{0}anonymous{}", self.anonymous_layers))
                        }
                    };
                    // Register parents first so a nested layer ranks above them.
                    let mut prefix = String::new();
                    for part in name.split('.') {
                        if !prefix.is_empty() {
                            prefix.push('.');
                        }
                        prefix.push_str(part);
                        self.layer_index(&prefix);
                    }
                    out.extend(self.rules(rules, Some(&name), depth + 1));
                }
                CssRule::LayerStatement(names) => {
                    for name in names {
                        self.layer_index(&qualified(name));
                    }
                }
                CssRule::Property(rule) => {
                    if let Some(initial) = &rule.initial_value
                        && self.registered.len() < 1024
                    {
                        self.registered.push((
                            rule.name.clone(),
                            initial.trim().to_owned(),
                            rule.inherits.trim().eq_ignore_ascii_case("true"),
                        ));
                    }
                }
                CssRule::FontFace(face) if top => {
                    let descriptors: String = face
                        .descriptors()
                        .map(|(name, value)| format!("{name}: {value};"))
                        .collect();
                    self.font_faces.push(parser::font_face_rule(&descriptors));
                }
                CssRule::Import { url, media, .. } if top => self.imports.push(ImportRule {
                    url: url.clone(),
                    media: if media.trim().is_empty() {
                        Vec::new()
                    } else {
                        parse_media_query_list(media)
                    },
                }),
                CssRule::Container { .. } => self.unsupported.push("@container".into()),
                CssRule::Keyframes { .. } => self.unsupported.push("@keyframes".into()),
                CssRule::FontFeatureValues(_) => {
                    self.unsupported.push("@font-feature-values".into())
                }
                // Namespaces are declared before the walk; the cascade has no nesting yet.
                CssRule::Namespace { .. }
                | CssRule::NestedDeclarations(_)
                | CssRule::FontFace(_)
                | CssRule::Import { .. }
                | CssRule::Unported { .. } => {}
            }
        }
        out
    }

    /// A group rule's style rules, or `None` past the nesting limit (the rule is dropped).
    fn nested(
        &mut self,
        rules: &[CssRule],
        layer: Option<&str>,
        depth: usize,
    ) -> Option<Vec<Rule>> {
        (depth < 32).then(|| self.rules(rules, layer, depth + 1))
    }
}

impl StyleSheet {
    /// The sheet for the native cascade, without parsing its text again.
    pub fn cascade(&self) -> parser::StyleSheet {
        wega_css_selectors::with_namespaces(|| {
            for rule in &self.rules {
                if let CssRule::Namespace { prefix, url } = rule {
                    wega_css_selectors::declare_namespace(prefix.as_deref(), url);
                }
            }
            let mut cx = Cascade::default();
            let rules = cx.rules(&self.rules, None, 0);
            parser::StyleSheet {
                rules,
                font_faces: cx.font_faces,
                imports: cx.imports,
                unsupported: cx.unsupported,
                registered_properties: cx.registered,
                index: Default::default(),
            }
            .finish()
        })
    }
}
