//! `aspect-ratio` (CSS Sizing 4 §5.1).
//!
//! Reference (concepts, not code): Stylo `values/generics/position.rs`, `values/generics/ratio.rs`.
use crate::*;

/// `auto || <ratio>` with a ratio; plain `auto` is `None` where this is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AspectRatio {
    pub width: f32,
    pub height: f32,
    /// Replaced elements use their natural ratio, and others apply this one to the content box.
    pub auto: bool,
}

impl AspectRatio {
    /// The outer `None` is an invalid value.
    pub fn parse(value: &str) -> Option<Option<Self>> {
        let lower = value.trim().to_ascii_lowercase();
        let (rest, auto) = match lower.strip_prefix("auto") {
            Some(rest) => (rest, true),
            None => match lower.strip_suffix("auto") {
                Some(rest) => (rest, true),
                None => (lower.as_str(), false),
            },
        };
        let rest = rest.trim();
        if rest.is_empty() {
            return auto.then_some(None);
        }
        // The slash is the one outside of functions.
        let mut depth = 0;
        let slash = rest.char_indices().find_map(|(i, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (c == '/' && depth == 0).then_some(i)
        });
        let number = |s: &str| {
            let plain = s.trim().parse::<f64>().ok().filter(|n| *n >= 0.0);
            // Math functions are clamped to the range of the property.
            plain.or_else(|| calc_number(s.trim()).map(|n| n.max(0.0)))
        };
        let (width, height) = match slash {
            Some(i) => (number(&rest[..i])?, number(&rest[i + 1..])?),
            None => (number(rest)?, 1.0),
        };
        Some(Some(Self {
            width: width as f32,
            height: height as f32,
            auto,
        }))
    }

    /// Width per height, unless the ratio is degenerate and behaves as `auto`.
    pub fn quotient(self) -> Option<f64> {
        let ratio = f64::from(self.width) / f64::from(self.height);
        (ratio.is_finite() && ratio > 0.0).then_some(ratio)
    }
}

impl std::fmt::Display for AspectRatio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let auto = if self.auto { "auto " } else { "" };
        write!(f, "{auto}{} / {}", self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes() {
        let css = |s| AspectRatio::parse(s).map(|r| r.map(|r| r.to_string()));
        for (value, expected) in [
            ("16/9", "16 / 9"),
            ("1.5", "1.5 / 1"),
            ("auto 1 / 2", "auto 1 / 2"),
            ("1 / 2 AUTO", "auto 1 / 2"),
            ("calc(4 / 2) / calc(1 - 3)", "2 / 0"),
        ] {
            assert_eq!(css(value), Some(Some(expected.to_owned())), "{value}");
        }
        assert_eq!(css("auto"), Some(None));
        for invalid in ["", "none", "-1 / 2", "1 /", "1 2", "auto auto", "1px / 2"] {
            assert_eq!(css(invalid), None, "{invalid}");
        }
        assert_eq!(
            AspectRatio::parse("0 / 1").unwrap().unwrap().quotient(),
            None
        );
    }
}
