//! Rule parsing, ported from Stylo `stylesheets/rule_parser.rs` (`TopLevelRuleParser`,
//! `NestedRuleParser`, `State`, `InsertRuleContext`) and `stylesheets/mod.rs`
//! (`CssRule::parse`) (MPL-2.0): the `@import` / `@namespace` / `@layer` ordering states,
//! nesting (declarations after a nested rule become nested declarations rules), which
//! rules a style rule may contain, and `insertRule()`'s errors.
use crate::font_face::{self, Outcome};
use crate::{
    Context, CssRule, CssomError, ImportLayer, Namespaces, font_feature_values, keyframes,
    property_rule,
};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, Delimiter, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser, Token,
};
use wega_css_parser::DeclarationBlock;
use wega_css_parser::properties_table::{NOT_IN_STYLE_RULES, canonical_property};
use wega_css_supports::Condition;

type Error = ParseError<()>;

/// Where a top-level rule may appear (Stylo `State`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Start = 1,
    EarlyLayers = 2,
    Imports = 3,
    Namespaces = 4,
    Body = 5,
}

/// The rules an enclosing rule is (Stylo `CssRuleType` in the nesting context).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Style,
    Group,
    Keyframes,
}

enum Prelude {
    Media(String),
    Supports(Condition),
    Container(String),
    Layer(Vec<String>),
    Keyframes(String),
    Import(String, ImportLayer, Option<Condition>, String),
    Namespace(Option<String>, String),
    FontFace,
    FontFeatureValues(String),
    Property(String),
}

/// The value of a declaration (everything before `!important`) and its importance.
pub(crate) fn declaration(input: &mut Parser<'_>) -> Result<(String, bool), Error> {
    let start = input.position();
    input.parse_until_before(Delimiter::Bang, |p| {
        while p.next().is_ok() {}
        Ok::<_, Error>(())
    })?;
    let value = input.slice_from(start).trim().to_owned();
    let important = input
        .try_parse(|p| {
            p.expect_delim('!')?;
            p.expect_ident_matching("important")
        })
        .is_ok();
    input.expect_exhausted()?;
    Ok((value, important))
}

/// A rule kept as written, with its CSSOM type.
fn unported(rule_type: u16, start: &ParserState, input: &mut Parser<'_>) -> CssRule {
    rest(input);
    let text = format!("{}}}", input.slice_from(start.position()).trim_end());
    CssRule::Unported { rule_type, text }
}

fn rest(input: &mut Parser<'_>) -> String {
    let start = input.position();
    while input.next().is_ok() {}
    input.slice_from(start).trim().to_owned()
}

/// `<layer-name>`: identifiers joined by `.` without whitespace, serialized.
fn layer_name(input: &mut Parser<'_>) -> Result<String, Error> {
    let mut names = vec![input.expect_ident()?.to_string()];
    while let Ok(name) = input.try_parse(|p| {
        match p.next_including_whitespace()? {
            Token::Delim('.') => {}
            _ => return Err(p.new_error_for_next_token::<()>()),
        }
        match p.next_including_whitespace()? {
            Token::Ident(name) => Ok(name.to_string()),
            _ => Err(p.new_error_for_next_token()),
        }
    }) {
        names.push(name);
    }
    Ok(names
        .iter()
        .map(|n| crate::ident_css(n))
        .collect::<Vec<_>>()
        .join("."))
}

/// The rule list the inserted rule goes into, and where.
struct Insert<'a> {
    rules: &'a [CssRule],
    index: usize,
}

impl Insert<'_> {
    /// Stylo `InsertRuleContext::max_rule_state_at_index`.
    fn max_state_at(&self, index: usize) -> State {
        match self.rules.get(index) {
            Some(CssRule::Import { .. }) => State::Imports,
            Some(CssRule::Namespace { .. }) => State::Namespaces,
            Some(CssRule::LayerStatement(_)) => {
                let next = self.rules[index + 1..]
                    .iter()
                    .find(|r| !matches!(r, CssRule::LayerStatement(_)));
                if matches!(
                    next,
                    Some(CssRule::Import { .. } | CssRule::Namespace { .. })
                ) {
                    State::EarlyLayers
                } else {
                    State::Body
                }
            }
            _ => State::Body,
        }
    }
}

struct RuleParser<'a> {
    cx: &'a dyn Context,
    state: State,
    nesting: Vec<Kind>,
    namespaces: Namespaces,
    insert: Option<Insert<'a>>,
    dom_error: Option<CssomError>,
    rules: Vec<CssRule>,
    /// Declarations since the last rule at this level.
    block: DeclarationBlock,
    has_declarations: bool,
    wants_first: bool,
    first: DeclarationBlock,
}

impl<'a> RuleParser<'a> {
    fn new(cx: &'a dyn Context, state: State, namespaces: Namespaces) -> Self {
        RuleParser {
            cx,
            state,
            nesting: Vec::new(),
            namespaces,
            insert: None,
            dom_error: None,
            rules: Vec::new(),
            block: DeclarationBlock::default(),
            has_declarations: false,
            wants_first: false,
            first: DeclarationBlock::default(),
        }
    }

    fn in_style_rule(&self) -> bool {
        self.nesting.contains(&Kind::Style)
    }

    fn fail<T>(&mut self, error: CssomError, input: &mut Parser<'_>) -> Result<T, Error> {
        self.dom_error = Some(error);
        Err(input.new_error_for_next_token())
    }

    /// Stylo `TopLevelRuleParser::check_state`.
    fn check_state(&mut self, new: State) -> Result<(), CssomError> {
        if self.state > new {
            return Err(CssomError::HierarchyRequest);
        }
        let Some(insert) = &self.insert else {
            return Ok(());
        };
        if new > insert.max_state_at(insert.index) {
            return Err(CssomError::HierarchyRequest);
        }
        if new == State::Namespaces
            && insert.rules[insert.index..]
                .iter()
                .any(|r| !matches!(r, CssRule::Namespace { .. }))
        {
            return Err(CssomError::InvalidState);
        }
        Ok(())
    }

    fn flush_declarations(&mut self) {
        let wants_first = std::mem::take(&mut self.wants_first);
        if !std::mem::take(&mut self.has_declarations) {
            return;
        }
        let block = std::mem::take(&mut self.block);
        if wants_first {
            self.first = block;
        } else {
            self.rules.push(CssRule::NestedDeclarations(block));
        }
    }

    /// The rules (and, for a style rule, the leading declarations) of a nested block.
    fn parse_nested(
        &mut self,
        input: &mut Parser<'_>,
        kind: Kind,
        wants_first: bool,
    ) -> (DeclarationBlock, Vec<CssRule>) {
        self.nesting.push(kind);
        let rules = std::mem::take(&mut self.rules);
        let first = std::mem::take(&mut self.first);
        self.wants_first = wants_first;
        let mut body = RuleBodyParser::new(input, self);
        while body.next().is_some() {}
        self.flush_declarations();
        let nested = std::mem::replace(&mut self.rules, rules);
        let first = std::mem::replace(&mut self.first, first);
        self.nesting.pop();
        (first, nested)
    }

    /// Stylo `NestedRuleParser::parse_at_rule_prelude`.
    fn at_rule_prelude(&mut self, name: &str, input: &mut Parser<'_>) -> Result<Prelude, Error> {
        let name = name.to_ascii_lowercase();
        Ok(match name.as_str() {
            "media" => Prelude::Media(self.cx.media_list(&rest(input))),
            "supports" => match Condition::parse(&rest(input)) {
                Some(condition) => Prelude::Supports(condition),
                None => return Err(input.new_error_for_next_token()),
            },
            "container" => match self.cx.container_condition(&rest(input)) {
                Some(condition) => Prelude::Container(condition),
                None => return Err(input.new_error_for_next_token()),
            },
            "layer" => Prelude::Layer(
                input
                    .try_parse(|p| p.parse_comma_separated(layer_name))
                    .unwrap_or_default(),
            ),
            "keyframes" | "-webkit-keyframes" => match keyframes::name(input) {
                Some(name) => Prelude::Keyframes(name),
                None => return Err(input.new_error_for_next_token()),
            },
            "font-face" => Prelude::FontFace,
            "font-feature-values" => match font_feature_values::families(input) {
                Ok(families) => Prelude::FontFeatureValues(families),
                Err(_) => return Err(input.new_error_for_next_token()),
            },
            "property" => match property_rule::name(input) {
                Ok(name) => Prelude::Property(name),
                Err(_) => return Err(input.new_error_for_next_token()),
            },
            _ => return Err(input.new_error_for_next_token()),
        })
    }

    /// Stylo `NestedRuleParser::at_rule_allowed`.
    fn at_rule_allowed(&self, prelude: &Prelude) -> bool {
        match prelude {
            Prelude::Media(_)
            | Prelude::Supports(_)
            | Prelude::Container(_)
            | Prelude::Layer(_) => true,
            _ => !self.in_style_rule(),
        }
    }

    fn group(&mut self, input: &mut Parser<'_>) -> Vec<CssRule> {
        self.parse_nested(input, Kind::Group, false).1
    }

    fn nested_block(
        &mut self,
        prelude: Prelude,
        start: &ParserState,
        input: &mut Parser<'_>,
    ) -> Result<(), Error> {
        if !self.at_rule_allowed(&prelude) {
            return self.fail(CssomError::HierarchyRequest, input);
        }
        self.flush_declarations();
        let rule = match prelude {
            Prelude::Media(media) => CssRule::Media {
                media,
                rules: self.group(input),
            },
            Prelude::Supports(condition) => CssRule::Supports {
                condition,
                rules: self.group(input),
            },
            Prelude::Container(condition) => CssRule::Container {
                condition,
                rules: self.group(input),
            },
            Prelude::Layer(names) if names.len() <= 1 => CssRule::LayerBlock {
                name: names.into_iter().next(),
                rules: self.group(input),
            },
            Prelude::Keyframes(name) => {
                self.nesting.push(Kind::Keyframes);
                let keyframes = keyframes::keyframes(input, self.cx.values());
                self.nesting.pop();
                CssRule::Keyframes { name, keyframes }
            }
            Prelude::FontFace => match font_face::parse(input) {
                Outcome::Rule(rule) => CssRule::FontFace(rule),
                Outcome::Invalid => return Err(input.new_error_for_next_token()),
                Outcome::Unported => unported(5, start, input),
            },
            Prelude::FontFeatureValues(families) => {
                CssRule::FontFeatureValues(font_feature_values::parse(families, input))
            }
            Prelude::Property(name) => match property_rule::parse(name, input) {
                Outcome::Rule(rule) => CssRule::Property(rule),
                Outcome::Invalid => return Err(input.new_error_for_next_token()),
                Outcome::Unported => unported(20, start, input),
            },
            Prelude::Layer(_) | Prelude::Import(..) | Prelude::Namespace(..) => {
                return Err(input.new_error_for_next_token());
            }
        };
        self.rules.push(rule);
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for RuleParser<'_> {
    type Prelude = Prelude;
    type AtRule = ();
    type Error = ();

    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<Prelude, Error> {
        if !self.nesting.is_empty() {
            return self.at_rule_prelude(&name, input);
        }
        if name.eq_ignore_ascii_case("charset") {
            return self.fail(CssomError::HierarchyRequest, input);
        }
        if name.eq_ignore_ascii_case("import") {
            if let Err(e) = self.check_state(State::Imports) {
                return self.fail(e, input);
            }
            let url = input.expect_url_or_string()?.to_string();
            let layer = if input
                .try_parse(|p| p.expect_ident_matching("layer"))
                .is_ok()
            {
                ImportLayer::Anonymous
            } else {
                input
                    .try_parse(|p| {
                        p.expect_function_matching("layer")?;
                        p.parse_nested_block(layer_name)
                    })
                    .map_or(ImportLayer::None, ImportLayer::Named)
            };
            let supports = input
                .try_parse(|p| {
                    p.expect_function_matching("supports")?;
                    p.parse_nested_block(|p| {
                        Condition::parse_condition_or_declaration(&rest(p))
                            .ok_or_else(|| p.new_error_for_next_token::<()>())
                    })
                })
                .ok();
            let media = self.cx.media_list(&rest(input));
            return Ok(Prelude::Import(url, layer, supports, media));
        }
        if name.eq_ignore_ascii_case("namespace") {
            if let Err(e) = self.check_state(State::Namespaces) {
                return self.fail(e, input);
            }
            let prefix = input.try_parse(|p| p.expect_ident_cloned()).ok();
            let url = input.expect_url_or_string()?.to_string();
            return Ok(Prelude::Namespace(prefix.map(|p| p.to_string()), url));
        }
        if name.eq_ignore_ascii_case("layer") {
            let state = if self.state <= State::EarlyLayers {
                State::EarlyLayers
            } else {
                State::Body
            };
            if let Err(e) = self.check_state(state) {
                return self.fail(e, input);
            }
        }
        self.at_rule_prelude(&name, input)
    }

    fn parse_block(
        &mut self,
        prelude: Prelude,
        start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), Error> {
        if self.nesting.is_empty() {
            if let Err(e) = self.check_state(State::Body) {
                return self.fail(e, input);
            }
            self.nested_block(prelude, start, input)?;
            self.state = State::Body;
            return Ok(());
        }
        self.nested_block(prelude, start, input)
    }

    fn rule_without_block(&mut self, prelude: Prelude, _: &ParserState) -> Result<(), ()> {
        let top = self.nesting.is_empty();
        let rule = match prelude {
            Prelude::Import(url, layer, supports, media) if top => {
                self.state = State::Imports;
                CssRule::Import {
                    url,
                    layer,
                    supports,
                    media,
                }
            }
            Prelude::Namespace(prefix, url) if top => {
                match &prefix {
                    Some(prefix) => {
                        self.namespaces.prefixes.retain(|(p, _)| p != prefix);
                        self.namespaces.prefixes.push((prefix.clone(), url.clone()));
                    }
                    None => self.namespaces.default = Some(url.clone()),
                }
                self.state = State::Namespaces;
                CssRule::Namespace { prefix, url }
            }
            Prelude::Layer(names) if !names.is_empty() && !self.in_style_rule() => {
                if top {
                    self.state = if self.state <= State::EarlyLayers {
                        State::EarlyLayers
                    } else {
                        State::Body
                    };
                }
                CssRule::LayerStatement(names)
            }
            _ => return Err(()),
        };
        self.flush_declarations();
        self.rules.push(rule);
        Ok(())
    }
}

impl<'i> QualifiedRuleParser<'i> for RuleParser<'_> {
    type Prelude = String;
    type QualifiedRule = ();
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<String, Error> {
        if self.nesting.is_empty()
            && let Err(e) = self.check_state(State::Body)
        {
            return self.fail(e, input);
        }
        let text = rest(input);
        let nested = self.in_style_rule();
        self.cx
            .selectors(&text, nested, &self.namespaces)
            .ok_or_else(|| input.new_error_for_next_token())
    }

    fn parse_block(
        &mut self,
        selectors: String,
        start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), Error> {
        self.flush_declarations();
        let body = input.position();
        let (block, rules) = self.parse_nested(input, Kind::Style, true);
        self.rules.push(CssRule::Style {
            selectors,
            block,
            rules,
            location: start.source_location(),
            source: input.slice_from(body).to_owned(),
        });
        if self.nesting.is_empty() {
            self.state = State::Body;
        }
        Ok(())
    }
}

impl<'i> DeclarationParser<'i> for RuleParser<'_> {
    type Declaration = ();
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> Result<(), Error> {
        let (value, important) = declaration(input)?;
        let canonical = canonical_property(&name);
        if canonical.is_some_and(|c| NOT_IN_STYLE_RULES.contains(&c.as_str())) {
            return Err(input.new_error_for_next_token());
        }
        if self
            .block
            .append(&name, &value, important, self.cx.values())
        {
            self.has_declarations = true;
            Ok(())
        } else {
            Err(input.new_error_for_next_token())
        }
    }
}

impl<'i> RuleBodyItemParser<'i, (), ()> for RuleParser<'_> {
    fn parse_qualified(&self) -> bool {
        true
    }
    fn parse_declarations(&self) -> bool {
        self.in_style_rule()
    }
}

/// Parse a whole stylesheet.
pub(crate) fn parse_sheet(css: &str, cx: &dyn Context) -> crate::StyleSheet {
    let mut input = Parser::new(css);
    let mut parser = RuleParser::new(cx, State::Start, Namespaces::default());
    let mut sheet = StyleSheetParser::new(&mut input, &mut parser);
    while sheet.next().is_some() {}
    crate::StyleSheet {
        rules: parser.rules,
        namespaces: parser.namespaces,
    }
}

/// The `@import` rules a sheet applies: those before its first rule of another kind
/// (Stylo's ordering states), without parsing the rest of the sheet.
pub(crate) fn imports(css: &str, cx: &dyn Context) -> Vec<CssRule> {
    let mut input = Parser::new(css);
    let mut parser = RuleParser::new(cx, State::Start, Namespaces::default());
    let mut sheet = StyleSheetParser::new(&mut input, &mut parser);
    while sheet.next().is_some() && sheet.parser.state <= State::Imports {}
    parser
        .rules
        .into_iter()
        .filter(|r| matches!(r, CssRule::Import { .. }))
        .collect()
}

/// Parse `css` as one rule for `insertRule()` at `index` of the top-level `rules` (Stylo
/// `CssRule::parse`).
pub(crate) fn parse_for_insert(
    css: &str,
    rules: &[CssRule],
    index: usize,
    namespaces: &Namespaces,
    cx: &dyn Context,
) -> Result<CssRule, CssomError> {
    let insert = Insert { rules, index };
    let state = if index == 0 {
        State::Start
    } else {
        insert.max_state_at(index - 1)
    };
    let mut parser = RuleParser::new(cx, state, namespaces.clone());
    parser.insert = Some(insert);
    let mut input = Parser::new(css);
    if input
        .try_parse(|i| cssparser::parse_one_rule(i, &mut parser))
        .is_ok()
        && let Some(rule) = parser.rules.pop()
    {
        return Ok(rule);
    }
    Err(parser.dom_error.unwrap_or(CssomError::Syntax))
}
