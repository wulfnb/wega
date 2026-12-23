//! `@font-feature-values`: the family names and the feature value blocks.
//!
//! Ported from Stylo `stylesheets/font_feature_values_rule.rs` (`parse_family_name_list`,
//! `FontFeatureValuesRule`, `FFVDeclaration`, `SingleValue`, `PairValues`, `VectorValues`,
//! `update_or_push`) (MPL-2.0), as the Servo build parses it: the blocks are recognized only
//! inside the rule.
use crate::font_face::{PResult, family_name, invalid};
use crate::{Context, DroppedKind};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, Parser, ParserState, QualifiedRuleParser,
    RuleBodyItemParser, RuleBodyParser, Token,
};

/// The feature value blocks, in serialization order, with their value types.
const BLOCKS: [(&str, Kind); 6] = [
    ("swash", Kind::Single),
    ("stylistic", Kind::Single),
    ("ornaments", Kind::Single),
    ("annotation", Kind::Single),
    ("character-variant", Kind::Pair),
    ("styleset", Kind::Vector),
];

#[derive(Clone, Copy)]
enum Kind {
    Single,
    Pair,
    Vector,
}

/// A non-negative `<integer>`.
fn integer(input: &mut Parser<'_>) -> PResult<String> {
    match *input.next()? {
        Token::Number {
            int_value: Some(v), ..
        } if v >= 0 => Ok(v.to_string()),
        _ => invalid(),
    }
}

/// A declaration value of `kind`, serialized.
fn value(kind: Kind, input: &mut Parser<'_>) -> PResult<String> {
    let mut values = vec![integer(input)?];
    match kind {
        Kind::Single => {}
        Kind::Pair => {
            if !input.is_exhausted() {
                values.push(integer(input)?);
            }
        }
        Kind::Vector => {
            while !input.is_exhausted() {
                values.push(integer(input)?);
            }
        }
    }
    Ok(values.join(" "))
}

/// A `@font-feature-values` rule.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FontFeatureValues {
    /// The family names, serialized and comma-separated.
    pub families: String,
    /// Each block's declarations as `(name, value)`, in [`BLOCKS`] order.
    blocks: [Vec<(String, String)>; 6],
}

impl FontFeatureValues {
    /// `cssText` (Stylo `FontFeatureValuesRule::to_css`).
    pub fn to_css(&self) -> String {
        let mut out = format!("@font-feature-values {} {{\n", self.families);
        for ((name, _), declarations) in BLOCKS.iter().zip(&self.blocks) {
            if declarations.is_empty() {
                continue;
            }
            out.push_str(&format!("@{name} {{\n"));
            for (name, value) in declarations {
                out.push_str(&format!("{}: {value};\n", crate::ident_css(name)));
            }
            out.push_str("}\n");
        }
        out.push('}');
        out
    }
}

/// The declarations of one block (Stylo `FFVDeclarationsParser`).
struct Declarations<'a> {
    kind: Kind,
    declarations: &'a mut Vec<(String, String)>,
}

impl<'i> AtRuleParser<'i> for Declarations<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for Declarations<'_> {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();
}

impl<'i> DeclarationParser<'i> for Declarations<'_> {
    type Declaration = ();
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> PResult<()> {
        let value = input.parse_entirely(|p| value(self.kind, p))?;
        match self.declarations.iter_mut().find(|(n, _)| **n == *name) {
            Some(existing) => existing.1 = value,
            None => self.declarations.push((name.to_string(), value)),
        }
        Ok(())
    }
}

impl<'i> RuleBodyItemParser<'i, (), ()> for Declarations<'_> {
    fn parse_qualified(&self) -> bool {
        false
    }
    fn parse_declarations(&self) -> bool {
        true
    }
}

/// The rule's body (Stylo `FontFeatureValuesRuleParser`).
struct Blocks<'a> {
    cx: &'a dyn Context,
    rule: FontFeatureValues,
}

impl<'i> QualifiedRuleParser<'i> for Blocks<'_> {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();
}

impl<'i> DeclarationParser<'i> for Blocks<'_> {
    type Declaration = ();
    type Error = ();
}

impl<'i> AtRuleParser<'i> for Blocks<'_> {
    type Prelude = usize;
    type AtRule = ();
    type Error = ();

    fn parse_prelude(&mut self, name: CowRcStr<'i>, _: &mut Parser<'i>) -> PResult<usize> {
        match BLOCKS
            .iter()
            .position(|(n, _)| name.eq_ignore_ascii_case(n))
        {
            Some(index) => Ok(index),
            None => invalid(),
        }
    }

    fn parse_block(
        &mut self,
        index: usize,
        _: &ParserState,
        input: &mut Parser<'i>,
    ) -> PResult<()> {
        let mut parser = Declarations {
            kind: BLOCKS[index].1,
            declarations: &mut self.rule.blocks[index],
        };
        let body = RuleBodyParser::new(input, &mut parser);
        crate::exhaust(body, DroppedKind::FontFeatureValues, self.cx);
        Ok(())
    }
}

impl<'i> RuleBodyItemParser<'i, (), ()> for Blocks<'_> {
    fn parse_qualified(&self) -> bool {
        true
    }
    fn parse_declarations(&self) -> bool {
        false
    }
}

/// `@font-feature-values` prelude: a comma-separated list of family names.
pub(crate) fn families(input: &mut Parser<'_>) -> PResult<String> {
    Ok(input.parse_comma_separated(family_name)?.join(", "))
}

/// The block of a `@font-feature-values` rule (Stylo `FontFeatureValuesRule::parse`).
pub(crate) fn parse(
    families: String,
    input: &mut Parser<'_>,
    cx: &dyn Context,
) -> FontFeatureValues {
    let mut parser = Blocks {
        cx,
        rule: FontFeatureValues {
            families,
            ..FontFeatureValues::default()
        },
    };
    let body = RuleBodyParser::new(input, &mut parser);
    crate::exhaust(body, DroppedKind::FontFeatureValues, cx);
    parser.rule
}
