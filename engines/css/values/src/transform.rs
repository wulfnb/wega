//! `transform`, and the individual `translate`, `rotate` and `scale` properties.
//!
//! References (concepts, not code): CSS Transforms 1 §8 and 2 §5; Stylo
//! `values/computed/transform.rs`. Without perspective, depth does not show, so the
//! 3D forms that stay in the plane are flattened to it.
use crate::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum TransformFunction {
    /// Percentages resolve against the border box.
    Translate(Length, Length),
    Matrix([f64; 6]),
}

/// A list of transform functions, applied from last to first.
#[derive(Debug, Clone, PartialEq)]
pub struct Transform(Vec<TransformFunction>);

const MAX_FUNCTIONS: usize = 32;

impl Transform {
    pub fn parse(s: &str) -> Option<Self> {
        let mut rest = s.trim();
        let mut functions = Vec::new();
        while !rest.is_empty() {
            if functions.len() == MAX_FUNCTIONS {
                return None;
            }
            let open = rest.find('(')?;
            let close = open + closing_parenthesis(&rest[open..])?;
            functions.push(function(rest[..open].trim(), &rest[open + 1..close])?);
            rest = rest[close + 1..].trim_start();
        }
        (!functions.is_empty()).then_some(Self(functions))
    }

    /// The `translate` property: one to three lengths, the third being depth.
    pub fn parse_translate(s: &str) -> Option<Self> {
        let parts = components(s);
        let (x, y) = translation(&parts, 3)?;
        Some(Self(vec![TransformFunction::Translate(x, y)]))
    }

    /// The `rotate` property, about the axis that points out of the page.
    pub fn parse_rotate(s: &str) -> Option<Self> {
        let radians = match components(s).as_slice() {
            [a] => angle(a)?,
            ["z", a] | [a, "z"] | ["0", "0", "1", a] => angle(a)?,
            _ => return None,
        };
        Some(Self(vec![rotation(radians)]))
    }

    /// The `scale` property: one to three factors, the third being depth.
    pub fn parse_scale(s: &str) -> Option<Self> {
        let factors: Vec<f64> = components(s)
            .into_iter()
            .map(factor)
            .collect::<Option<_>>()?;
        let (x, y) = match factors.as_slice() {
            [both] => (*both, *both),
            [x, y] | [x, y, _] => (*x, *y),
            _ => return None,
        };
        Some(Self(vec![TransformFunction::Matrix([
            x, 0.0, 0.0, y, 0.0, 0.0,
        ])]))
    }

    /// The matrix for a border box of `width` by `height`.
    pub fn resolve(&self, width: f64, height: f64, font_size: f64) -> kurbo::Affine {
        self.0
            .iter()
            .map(|function| match function {
                TransformFunction::Translate(x, y) => kurbo::Affine::translate((
                    x.resolve(width, font_size, 16.0),
                    y.resolve(height, font_size, 16.0),
                )),
                TransformFunction::Matrix(m) => kurbo::Affine::new(*m),
            })
            .fold(kurbo::Affine::IDENTITY, |all, t| all * t)
    }

    /// Resolve viewport units against the current style pass's viewport.
    pub fn viewport_resolved(mut self) -> Self {
        for function in &mut self.0 {
            if let TransformFunction::Translate(x, y) = function {
                (*x, *y) = (viewport_px(*x), viewport_px(*y));
            }
        }
        self
    }
}

/// Offset of the parenthesis that closes the one `s` starts with.
fn closing_parenthesis(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    s.char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        (depth == 0).then_some(i)
    })
}

fn angle(v: &str) -> Option<f64> {
    let units = [
        ("grad", std::f64::consts::PI / 200.0),
        ("deg", std::f64::consts::PI / 180.0),
        ("rad", 1.0),
        ("turn", std::f64::consts::TAU),
    ];
    let value = match units
        .iter()
        .find_map(|(unit, scale)| Some((v.strip_suffix(unit)?, scale)))
    {
        Some((number, scale)) => number.parse::<f64>().ok()? * scale,
        None => v.parse::<f64>().ok().filter(|v| *v == 0.0)?,
    };
    value.is_finite().then_some(value)
}

fn rotation(radians: f64) -> TransformFunction {
    TransformFunction::Matrix(kurbo::Affine::rotate(radians).as_coeffs())
}

fn factor(v: &str) -> Option<f64> {
    match v.strip_suffix('%') {
        Some(percent) => css_number(percent).map(|v| v / 100.0),
        None => css_number(v),
    }
}

fn translation(parts: &[&str], most: usize) -> Option<(Length, Length)> {
    if parts.is_empty() || parts.len() > most {
        return None;
    }
    let mut lengths = Vec::new();
    for part in parts {
        lengths.push(Length::parse(part).filter(|l| *l != Length::Auto)?);
    }
    Some((lengths[0], *lengths.get(1).unwrap_or(&Length::Px(0.0))))
}

fn function(name: &str, args: &str) -> Option<TransformFunction> {
    use TransformFunction::{Matrix, Translate};
    let args: Vec<&str> = top_level_commas(args).into_iter().map(str::trim).collect();
    let numbers = || -> Option<Vec<f64>> { args.iter().map(|a| factor(a)).collect() };
    let zero = Length::Px(0.0);
    let name = name.to_ascii_lowercase();
    Some(match (name.as_str(), args.len()) {
        ("matrix", 6) => Matrix(numbers()?.try_into().ok()?),
        ("translate", _) => {
            let (x, y) = translation(&args, 2)?;
            Translate(x, y)
        }
        ("translate3d", 3) => {
            let (x, y) = translation(&args, 3)?;
            Translate(x, y)
        }
        ("translatex", 1) => Translate(translation(&args, 1)?.0, zero),
        ("translatey", 1) => Translate(zero, translation(&args, 1)?.0),
        ("translatez", 1) => {
            translation(&args, 1)?;
            Translate(zero, zero)
        }
        ("scale" | "scale3d" | "scalex" | "scaley" | "scalez", count) => {
            let n = numbers()?;
            let (x, y) = match (name.as_str(), count) {
                ("scale", 1) => (n[0], n[0]),
                ("scale", 2) | ("scale3d", 3) => (n[0], n[1]),
                ("scalex", 1) => (n[0], 1.0),
                ("scaley", 1) => (1.0, n[0]),
                ("scalez", 1) => (1.0, 1.0),
                _ => return None,
            };
            Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
        }
        ("rotate" | "rotatez", 1) => rotation(angle(args[0])?),
        ("skew", 1 | 2) => {
            let y = args.get(1).map_or(Some(0.0), |a| angle(a))?;
            Matrix([1.0, y.tan(), angle(args[0])?.tan(), 1.0, 0.0, 0.0])
        }
        ("skewx", 1) => Matrix([1.0, 0.0, angle(args[0])?.tan(), 1.0, 0.0, 0.0]),
        ("skewy", 1) => Matrix([1.0, angle(args[0])?.tan(), 0.0, 1.0, 0.0, 0.0]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: Option<Transform>) -> [f64; 6] {
        t.unwrap()
            .resolve(200.0, 100.0, 10.0)
            .as_coeffs()
            .map(|v| (v * 1000.0).round() / 1000.0)
    }

    #[test]
    fn percentages_resolve_against_the_box_and_functions_nest() {
        assert_eq!(
            at(Transform::parse("translate(-50%, calc(-50% + 1em))")),
            [1.0, 0.0, 0.0, 1.0, -100.0, -40.0]
        );
        assert_eq!(
            at(Transform::parse("scale(2) translateX(10px)")),
            [2.0, 0.0, 0.0, 2.0, 20.0, 0.0]
        );
        assert_eq!(
            at(Transform::parse("translate3d(5px,0,0) rotateZ(90deg)")),
            [0.0, 1.0, -1.0, 0.0, 5.0, 0.0]
        );
    }

    #[test]
    fn individual_properties() {
        assert_eq!(
            at(Transform::parse_translate("calc(calc(1/2*100%)*-1) 25%")),
            [1.0, 0.0, 0.0, 1.0, -100.0, 25.0]
        );
        assert_eq!(
            at(Transform::parse_scale("50% 2")),
            [0.5, 0.0, 0.0, 2.0, 0.0, 0.0]
        );
        assert_eq!(
            at(Transform::parse_rotate(".5turn")),
            [-1.0, 0.0, 0.0, -1.0, 0.0, 0.0]
        );
        assert!(Transform::parse_translate("auto").is_none());
    }

    #[test]
    fn invalid_lists_are_rejected() {
        for value in [
            "",
            "none",
            "translate(",
            "scale(1,2,3)",
            "rotate(4)",
            "foo(1)",
        ] {
            assert!(Transform::parse(value).is_none(), "{value}");
        }
    }
}
