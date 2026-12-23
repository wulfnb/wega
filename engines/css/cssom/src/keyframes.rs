//! `@keyframes`: the name, keyframe selectors and keyframe blocks.
//!
//! Ported from Stylo `stylesheets/keyframes_rule.rs` (`KeyframeSelector`,
//! `KeyframePercentage`, `parse_keyframe_list`) and `values/mod.rs` (`KeyframesName`)
//! (MPL-2.0). Timeline range names in keyframe selectors are behind a preference that is off.
use crate::parser::declaration;
use crate::{Context, DroppedKind};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, ToCss, Token,
};
use wega_css_parser::properties_table::{NOT_IN_KEYFRAMES, canonical_property};
use wega_css_parser::{DeclarationBlock, ValueEngine};

/// One keyframe: its selector list and declarations.
#[derive(Debug, Clone)]
pub struct Keyframe {
    pub selector: String,
    pub block: DeclarationBlock,
}

impl Keyframe {
    /// `cssText` of a `CSSKeyframeRule`.
    pub fn to_css(&self, engine: &dyn ValueEngine) -> String {
        format!("{} {{ {} }}", self.selector, self.block.to_css(engine))
    }
}

/// `@keyframes` prelude: a `<custom-ident>` other than `none`, or a non-empty string,
/// serialized as an identifier when it is a valid one.
pub(crate) fn name(input: &mut Parser<'_>) -> Option<String> {
    let name = match input.next().ok()?.clone() {
        Token::Ident(s) => {
            wega_css_specified::custom_ident(&s, &["none"])?;
            s.to_string()
        }
        Token::QuotedString(s) if !s.is_empty() => s.to_string(),
        _ => return None,
    };
    input.expect_exhausted().ok()?;
    Some(
        wega_css_specified::custom_ident(&name, &["none"]).unwrap_or_else(|| {
            let mut out = String::new();
            let _ = cssparser::serialize_string(&name, &mut out);
            out
        }),
    )
}

/// `from | to | <percentage [0,100]>`, comma-separated, serialized as percentages.
fn selectors(input: &mut Parser<'_>) -> Result<String, ParseError<()>> {
    let list = input.parse_comma_separated(|p| {
        let value = match p.next()? {
            Token::Ident(i) if i.eq_ignore_ascii_case("from") => 0.0,
            Token::Ident(i) if i.eq_ignore_ascii_case("to") => 1.0,
            Token::Percentage { unit_value, .. } if (0.0..=1.0).contains(unit_value) => *unit_value,
            _ => return Err(p.new_error_for_next_token()),
        };
        Ok(format!("{}%", (value * 100.0).to_css_string()))
    })?;
    Ok(list.join(", "))
}

struct KeyframeList<'e> {
    cx: &'e dyn Context,
}

impl<'i> AtRuleParser<'i> for KeyframeList<'_> {
    type Prelude = ();
    type AtRule = Keyframe;
    type Error = ();
}

impl<'i> DeclarationParser<'i> for KeyframeList<'_> {
    type Declaration = Keyframe;
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for KeyframeList<'_> {
    type Prelude = String;
    type QualifiedRule = Keyframe;
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<String, ParseError<()>> {
        selectors(input)
    }

    fn parse_block(
        &mut self,
        selector: String,
        _: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Keyframe, ParseError<()>> {
        let mut parser = KeyframeBlock {
            engine: self.cx.values(),
            block: DeclarationBlock::default(),
        };
        let body = RuleBodyParser::new(input, &mut parser);
        crate::exhaust(body, DroppedKind::Declaration, self.cx);
        Ok(Keyframe {
            selector,
            block: parser.block,
        })
    }
}

impl<'i> RuleBodyItemParser<'i, Keyframe, ()> for KeyframeList<'_> {
    fn parse_qualified(&self) -> bool {
        true
    }
    fn parse_declarations(&self) -> bool {
        false
    }
}

/// A keyframe's declarations: no `!important`, and no animation properties.
struct KeyframeBlock<'e> {
    engine: &'e dyn ValueEngine,
    block: DeclarationBlock,
}

impl<'i> AtRuleParser<'i> for KeyframeBlock<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for KeyframeBlock<'_> {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();
}

impl<'i> DeclarationParser<'i> for KeyframeBlock<'_> {
    type Declaration = ();
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> Result<(), ParseError<()>> {
        let (value, important) = declaration(input)?;
        let canonical = canonical_property(&name);
        if important || canonical.is_some_and(|c| NOT_IN_KEYFRAMES.contains(&c.as_str())) {
            return Err(input.new_error_for_next_token());
        }
        if self.block.append(&name, &value, false, self.engine) {
            Ok(())
        } else {
            Err(input.new_error_for_next_token())
        }
    }
}

impl<'i> RuleBodyItemParser<'i, (), ()> for KeyframeBlock<'_> {
    fn parse_qualified(&self) -> bool {
        false
    }
    fn parse_declarations(&self) -> bool {
        true
    }
}

/// The keyframes of an `@keyframes` block (invalid ones are dropped).
pub(crate) fn keyframes(input: &mut Parser<'_>, cx: &dyn Context) -> Vec<Keyframe> {
    let mut keyframes = Vec::new();
    let mut parser = KeyframeList { cx };
    let body = RuleBodyParser::new(input, &mut parser)
        .map(|item| item.map(|keyframe| keyframes.push(keyframe)));
    crate::exhaust(body, DroppedKind::KeyframeRule, cx);
    keyframes
}
