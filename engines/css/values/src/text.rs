//! `font-size-adjust`, `text-wrap` and the `lh` unit.
//!
//! References (concepts, not code): CSS Fonts 5 §4, CSS Text 4 §6, CSS Values 4 §6.1.1.
use crate::*;
use std::sync::Arc;

/// The aspect value (x-height over font size) that text is scaled to.
#[derive(Debug, Clone, PartialEq)]
pub enum FontSizeAdjust {
    Ratio(f64),
    /// `from-font` as declared: the ratio is that of the declaring element's font.
    FromOwnFont,
    /// `from-font` as computed, naming the font (family, weight, italic) it comes from.
    FromFont(Arc<(String, f32, bool)>),
}

impl FontSizeAdjust {
    /// `none` is `Some(None)`. Metrics other than the x-height are not supported.
    pub fn parse(value: &str) -> Option<Option<Self>> {
        let lower = value.trim().to_ascii_lowercase();
        let metric = lower
            .strip_prefix("ex-height")
            .map_or(lower.as_str(), str::trim_start);
        match metric {
            "none" if metric == lower => Some(None),
            "from-font" => Some(Some(Self::FromOwnFont)),
            _ => css_number(metric)
                .filter(|v| *v >= 0.0)
                .map(|v| Some(Self::Ratio(v))),
        }
    }
}

/// `text-wrap`: whether lines wrap, if given, and whether they are balanced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextWrap {
    pub wraps: Option<bool>,
    pub balance: Option<bool>,
}

impl TextWrap {
    /// `property` is `text-wrap` or one of its longhands.
    pub fn parse(property: &str, value: &str) -> Option<Self> {
        let whole = property == "text-wrap";
        let mut wrap = Self {
            wraps: None,
            balance: None,
        };
        for word in value.to_ascii_lowercase().split_ascii_whitespace() {
            let slot = match word {
                "wrap" | "nowrap" if property != "text-wrap-style" => &mut wrap.wraps,
                "auto" | "balance" | "stable" | "pretty" if property != "text-wrap-mode" => {
                    &mut wrap.balance
                }
                _ => return None,
            };
            if slot.replace(matches!(word, "wrap" | "balance")).is_some() {
                return None;
            }
        }
        if wrap.wraps.is_none() && wrap.balance.is_none() {
            return None;
        }
        if whole {
            wrap.wraps.get_or_insert(true);
            wrap.balance.get_or_insert(false);
        }
        Some(wrap)
    }
}

/// `value` with its `lh` lengths in px, or `None` if it has none.
pub fn resolve_line_height_units(value: &str, line_height: f64) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = String::new();
    let mut copied = 0;
    for (at, _) in value.match_indices(['l', 'L']) {
        let ends = bytes.get(at + 2).is_none_or(|c| !is_name(*c));
        if at < copied
            || !ends
            || !bytes[at + 1..]
                .first()
                .is_some_and(|c| matches!(c, b'h' | b'H'))
        {
            continue;
        }
        let digits = bytes[..at]
            .iter()
            .rposition(|c| !(c.is_ascii_digit() || *c == b'.'))
            .map_or(0, |i| i + 1);
        // A digit inside a name, such as `--x2lh`, does not start a number.
        let signed = digits > 0 && matches!(bytes[digits - 1], b'-' | b'+');
        let before = digits.checked_sub(1 + usize::from(signed));
        if before.is_some_and(|i| is_name(bytes[i])) {
            continue;
        }
        let Ok(number) = value[digits..at].parse::<f64>() else {
            continue;
        };
        out.push_str(&value[copied..digits]);
        out.push_str(&format!("{}px", number * line_height));
        copied = at + 2;
    }
    (copied > 0).then(|| out + &value[copied..])
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_') || c >= 0x80
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_height_units_become_pixels() {
        let px = |v| resolve_line_height_units(v, 20.0);
        assert_eq!(px("2lh").as_deref(), Some("40px"));
        assert_eq!(
            px("calc( -1lh - (.5LH / 2))").as_deref(),
            Some("calc( -20px - (10px / 2))")
        );
        for other in ["2vh", "3rlh", "var(--x2lh)", "lh", "2lhs"] {
            assert_eq!(px(other), None, "{other}");
        }
    }

    #[test]
    fn wrap_and_adjust_values() {
        let wrap = |w, b| {
            Some(TextWrap {
                wraps: w,
                balance: b,
            })
        };
        assert_eq!(
            TextWrap::parse("text-wrap", "balance"),
            wrap(Some(true), Some(true))
        );
        assert_eq!(
            TextWrap::parse("text-wrap", "nowrap"),
            wrap(Some(false), Some(false))
        );
        assert_eq!(
            TextWrap::parse("text-wrap-style", "balance"),
            wrap(None, Some(true))
        );
        assert_eq!(TextWrap::parse("text-wrap", "wrap wrap"), None);
        assert_eq!(FontSizeAdjust::parse("none"), Some(None));
        assert_eq!(
            FontSizeAdjust::parse("ex-height 0.5"),
            Some(Some(FontSizeAdjust::Ratio(0.5)))
        );
        assert_eq!(FontSizeAdjust::parse("cap-height 0.5"), None);
    }
}
