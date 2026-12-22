//! Stylo as the reference the native CSS engine is compared with in tests: property values,
//! rule trees and their edits. Nothing outside tests uses it.
use style::{
    context::QuirksMode,
    media_queries::MediaList,
    properties::{
        PropertyId, SourcePropertyDeclaration, declaration_block::parse_style_attribute,
        parse_one_declaration_into,
    },
    servo_arc::Arc,
    shared_lock::{Locked, SharedRwLock, ToCssWithGuard},
    stylesheets::{
        AllowImportRules, CssRuleType, CssRuleTypes, ImportRule, Origin, RulesMutateError,
        Stylesheet, StylesheetInDocument, StylesheetLoader, UrlExtraData,
        import_rule::{ImportLayer, ImportSheet, ImportSupportsCondition},
    },
    values::{CssUrl, SourceLocation},
};
use style_traits::{CssStringWriter, ParsingMode};
use wega_css_parser::ValueEngine;

/// Turns on the features Wega supports that this Stylo build leaves off.
pub(super) fn initialize_style_parsing() {
    static INITIALIZE: std::sync::Once = std::sync::Once::new();
    INITIALIZE.call_once(|| {
        style_config::set_pref!("layout.grid.enabled", true);
        style_config::set_pref!("layout.flexbox.balance", true);
        style_config::set_pref!("layout.unimplemented", true);
        style_config::set_pref!("layout.columns.enabled", true);
        style_config::set_pref!("layout.css.basic-shape-shape.enabled", true);
        style_config::set_pref!("layout.css.tree-counting-functions.enabled", true);
        style_config::set_pref!("layout.css.progress-function.enabled", true);
        style_config::set_pref!("layout.variable_fonts.enabled", true);
        style_config::set_pref!("layout.container-queries.enabled", true);
    });
}

/// `@import` rules load nothing.
struct NoLoader;
impl StylesheetLoader for NoLoader {
    fn request_stylesheet(
        &self,
        url: CssUrl,
        location: SourceLocation,
        lock: &SharedRwLock,
        _: Arc<Locked<MediaList>>,
        supports: Option<ImportSupportsCondition>,
        layer: ImportLayer,
    ) -> Arc<Locked<ImportRule>> {
        Arc::new(lock.wrap(ImportRule {
            url,
            stylesheet: ImportSheet::new_pending(),
            supports,
            layer,
            source_location: location,
        }))
    }
}

/// A stylesheet parsed by Stylo.
pub(super) struct StyloSheet {
    lock: SharedRwLock,
    sheet: Stylesheet,
}

impl StyloSheet {
    pub(super) fn parse(css: &str) -> Self {
        initialize_style_parsing();
        let lock = SharedRwLock::new();
        let sheet = Stylesheet::from_str(
            css,
            url::Url::parse("about:blank").unwrap().into(),
            Origin::Author,
            Arc::new(lock.wrap(MediaList::empty())),
            lock.clone(),
            Some(&NoLoader),
            None,
            QuirksMode::NoQuirks,
            AllowImportRules::Yes,
        );
        Self { lock, sheet }
    }

    /// The top-level rules: `(CSSRule.type, cssText)`.
    pub(super) fn rules(&self) -> Vec<(u16, String)> {
        let guard = self.lock.read();
        self.sheet
            .contents(&guard)
            .rules(&guard)
            .iter()
            .map(|rule| {
                let mut css = CssStringWriter::new();
                let _ = rule.to_css(&guard, &mut css);
                (rule.rule_type() as u16, css)
            })
            .collect()
    }

    /// `insertRule()`, with the name of the exception it throws.
    pub(super) fn insert(&mut self, rule: &str, index: usize) -> Result<(), &'static str> {
        let rules = self.sheet.contents(&self.lock.read()).rules.clone();
        let new = {
            let guard = self.lock.read();
            rules
                .read_with(&guard)
                .parse_rule_for_insert(
                    &self.lock,
                    rule,
                    self.sheet.contents(&guard),
                    index,
                    CssRuleTypes::default(),
                    None,
                    Some(&NoLoader),
                    AllowImportRules::Yes,
                )
                .map_err(exception)?
        };
        rules
            .write_with(&mut self.lock.write())
            .0
            .insert(index, new);
        Ok(())
    }

    /// `deleteRule()`, with the name of the exception it throws.
    pub(super) fn delete(&mut self, index: usize) -> Result<(), &'static str> {
        let rules = self.sheet.contents(&self.lock.read()).rules.clone();
        rules
            .write_with(&mut self.lock.write())
            .remove_rule(index)
            .map_err(exception)
    }
}

fn exception(error: RulesMutateError) -> &'static str {
    match error {
        RulesMutateError::Syntax => "SyntaxError",
        RulesMutateError::IndexSize => "IndexSizeError",
        RulesMutateError::HierarchyRequest => "HierarchyRequestError",
        RulesMutateError::InvalidState => "InvalidStateError",
    }
}

/// Stylo as the [`ValueEngine`] for declaration blocks: it validates one property's value,
/// serializes each longhand it sets, and serializes shorthands from longhand values.
pub(super) struct StyloValues {
    pub(super) url: UrlExtraData,
}

impl StyloValues {
    /// The property as an author style attribute sees it (as `parse_style_attribute` does).
    pub(super) fn property_id(&self, property: &str) -> Option<PropertyId> {
        let context = style::parser::ParserContext::new(
            Origin::Author,
            &self.url,
            Some(CssRuleType::Style),
            ParsingMode::DEFAULT,
            QuirksMode::NoQuirks,
            Default::default(),
            None,
            None,
            Default::default(),
        );
        PropertyId::parse(property, &context).ok()
    }
}

impl ValueEngine for StyloValues {
    fn parse(&self, property: &str, value: &str) -> Option<Vec<(String, String)>> {
        let id = self.property_id(property)?;
        let mut source = SourcePropertyDeclaration::default();
        parse_one_declaration_into(
            &mut source,
            id,
            value,
            Origin::Author,
            &self.url,
            None,
            ParsingMode::DEFAULT,
            QuirksMode::NoQuirks,
            CssRuleType::Style,
        )
        .ok()?;
        source
            .drain()
            .declarations
            .map(|declaration| {
                let mut css = String::new();
                declaration.to_css(&mut css).ok()?;
                Some((declaration.id().name().into_owned(), css))
            })
            .collect()
    }

    fn serialize_shorthand(&self, shorthand: &str, longhands: &[&str]) -> Option<String> {
        let names = wega_css_parser::properties_table::shorthand(shorthand)?.longhands;
        let css: String = names
            .iter()
            .zip(longhands)
            .map(|(name, value)| format!("{name}: {value}; "))
            .collect();
        let block = parse_style_attribute(
            &css,
            &self.url,
            None,
            QuirksMode::NoQuirks,
            CssRuleType::Style,
        );
        let id = self.property_id(shorthand)?;
        let mut out = CssStringWriter::new();
        block.property_value_to_css(&id, &mut out).ok()?;
        (!out.is_empty()).then_some(out)
    }
}
