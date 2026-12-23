//! Graphical effects: `box-shadow` layers and `filter` functions.
//!
//! Reference (concepts, not code): Stylo `values/{specified,computed}/effects.rs`.
use crate::*;

/// One `box-shadow` layer. Lengths are specified values until [`BoxShadow::resolve`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShadow<L = f64> {
    pub offset_x: L,
    pub offset_y: L,
    pub blur_radius: L,
    pub spread: L,
    /// `None` is `currentcolor`.
    pub color: Option<Color>,
    pub inset: bool,
}

impl BoxShadow<Length> {
    /// `none` (no layers) or a comma-separated list; `None` if any layer is invalid.
    pub fn parse_list(value: &str) -> Option<Vec<Self>> {
        if value.trim().eq_ignore_ascii_case("none") {
            return Some(Vec::new());
        }
        top_level_commas(value)
            .into_iter()
            .map(|layer| {
                let shadow = Shadow::parse(layer, 4, true)?;
                let [offset_x, offset_y, blur_radius, spread] = shadow.lengths;
                Some(Self {
                    offset_x,
                    offset_y,
                    blur_radius,
                    spread,
                    color: shadow.color,
                    inset: shadow.inset,
                })
            })
            .collect()
    }
    pub fn resolve(&self, font_size: f64, root_font_size: f64) -> BoxShadow {
        let px = |l: Length| viewport_px(l).resolve(0.0, font_size, root_font_size);
        BoxShadow {
            offset_x: px(self.offset_x),
            offset_y: px(self.offset_y),
            blur_radius: px(self.blur_radius).max(0.0),
            spread: px(self.spread),
            color: self.color,
            inset: self.inset,
        }
    }
}

/// The parts `box-shadow` and `drop-shadow()` share: 2 to `max` adjacent lengths, with an
/// optional color and `inset` before or after them.
struct Shadow {
    lengths: [Length; 4],
    color: Option<Color>,
    inset: bool,
}

impl Shadow {
    fn parse(value: &str, max: usize, allow_inset: bool) -> Option<Self> {
        let mut lengths: Vec<Length> = Vec::new();
        let (mut color, mut inset, mut ended) = (None, false, false);
        let mut has_color = false;
        for part in components(value) {
            if let Some(length) = shadow_length(part) {
                // The third length is a blur radius, which cannot be negative.
                let negative_blur = lengths.len() == 2
                    && matches!(length, Length::Px(v) | Length::Em(v) | Length::Rem(v) if v < 0.0);
                if ended || lengths.len() == max || negative_blur {
                    return None;
                }
                lengths.push(length);
                continue;
            }
            ended = !lengths.is_empty();
            if allow_inset && !inset && part.eq_ignore_ascii_case("inset") {
                inset = true;
            } else if !has_color {
                has_color = true;
                if !part.eq_ignore_ascii_case("currentcolor") {
                    color = Some(Color::parse(part)?);
                }
            } else {
                return None;
            }
        }
        if lengths.len() < 2 {
            return None;
        }
        lengths.resize(4, Length::Px(0.0));
        Some(Self {
            lengths: lengths.try_into().ok()?,
            color,
            inset,
        })
    }
}

fn shadow_length(part: &str) -> Option<Length> {
    Length::parse(part).filter(|l| !matches!(l, Length::Auto | Length::Percent(_)))
}

/// One `filter` function. Amounts are fractions and angles radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FilterFunction<L = f64> {
    /// The standard deviation of the blur.
    Blur(L),
    Brightness(f32),
    Contrast(f32),
    Grayscale(f32),
    HueRotate(f32),
    Invert(f32),
    Opacity(f32),
    Saturate(f32),
    Sepia(f32),
    DropShadow {
        offset_x: L,
        offset_y: L,
        /// The standard deviation of the shadow's blur, unlike `box-shadow`'s blur radius.
        blur: L,
        /// `None` is `currentcolor`.
        color: Option<Color>,
    },
}

impl FilterFunction<Length> {
    /// `none` (empty) or a list of functions; `None` if invalid, or if it holds a `url()`,
    /// which is not supported.
    pub fn parse_list(value: &str) -> Option<Vec<Self>> {
        if value.trim().eq_ignore_ascii_case("none") {
            return Some(Vec::new());
        }
        let list: Option<Vec<Self>> = split_functions(value)?
            .into_iter()
            .map(|(name, args)| Self::parse(&name, args.trim()))
            .collect();
        list.filter(|l| !l.is_empty())
    }
    fn parse(name: &str, args: &str) -> Option<Self> {
        let amount = || {
            if args.is_empty() {
                return Some(1.0);
            }
            let value = match args.strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().ok()? / 100.0,
                None => css_number(args)?,
            };
            (value >= 0.0 && value.is_finite()).then_some(value as f32)
        };
        let fraction = || amount().map(|v| v.min(1.0));
        Some(match name {
            "blur" if args.is_empty() => Self::Blur(Length::Px(0.0)),
            "blur" => {
                let length = shadow_length(args)?;
                if matches!(length, Length::Px(v) | Length::Em(v) | Length::Rem(v) if v < 0.0) {
                    return None;
                }
                Self::Blur(length)
            }
            "brightness" => Self::Brightness(amount()?),
            "contrast" => Self::Contrast(amount()?),
            "saturate" => Self::Saturate(amount()?),
            "grayscale" => Self::Grayscale(fraction()?),
            "invert" => Self::Invert(fraction()?),
            "opacity" => Self::Opacity(fraction()?),
            "sepia" => Self::Sepia(fraction()?),
            "hue-rotate" if matches!(args, "" | "0") => Self::HueRotate(0.0),
            "hue-rotate" => {
                let split = args.find(|c: char| c.is_ascii_alphabetic())?;
                let (number, unit) = args.split_at(split);
                Self::HueRotate(angle_degrees(number.parse().ok()?, unit)?.to_radians())
            }
            "drop-shadow" => {
                let shadow = Shadow::parse(args, 3, false)?;
                let [offset_x, offset_y, blur, _] = shadow.lengths;
                Self::DropShadow {
                    offset_x,
                    offset_y,
                    blur,
                    color: shadow.color,
                }
            }
            _ => return None,
        })
    }
    pub fn resolve(&self, font_size: f64, root_font_size: f64) -> FilterFunction {
        use FilterFunction as F;
        let px = |l: Length| viewport_px(l).resolve(0.0, font_size, root_font_size);
        match *self {
            Self::Blur(v) => F::Blur(px(v).max(0.0)),
            Self::Brightness(v) => F::Brightness(v),
            Self::Contrast(v) => F::Contrast(v),
            Self::Grayscale(v) => F::Grayscale(v),
            Self::HueRotate(v) => F::HueRotate(v),
            Self::Invert(v) => F::Invert(v),
            Self::Opacity(v) => F::Opacity(v),
            Self::Saturate(v) => F::Saturate(v),
            Self::Sepia(v) => F::Sepia(v),
            Self::DropShadow {
                offset_x,
                offset_y,
                blur,
                color,
            } => F::DropShadow {
                offset_x: px(offset_x),
                offset_y: px(offset_y),
                blur: px(blur).max(0.0),
                color,
            },
        }
    }
}

/// `name(args) name(args)…`, which need no space between them, with lowercase names.
fn split_functions(value: &str) -> Option<Vec<(String, &str)>> {
    let mut out = Vec::new();
    let mut rest = value.trim();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let mut depth = 0usize;
        let close = rest
            .char_indices()
            .skip_while(|(i, _)| *i < open)
            .find_map(|(i, ch)| {
                match ch {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(i)
            })?;
        out.push((rest[..open].to_ascii_lowercase(), &rest[open + 1..close]));
        rest = rest[close + 1..].trim_start();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadows_parse_every_layer_with_inset_and_current_color() {
        let layers =
            BoxShadow::parse_list("inset 0 1px 2px 3px rgba(0, 0, 0, 0.5), red 1em 0").unwrap();
        assert_eq!(layers.len(), 2);
        assert!(layers[0].inset && layers[0].color.is_some_and(|c| c.a == 128));
        let second = layers[1].resolve(20.0, 16.0);
        assert_eq!((second.offset_x, second.inset), (20.0, false));
        assert_eq!(
            BoxShadow::parse_list("0 0 currentcolor").unwrap()[0].color,
            None
        );
        assert_eq!(BoxShadow::parse_list("none"), Some(vec![]));
        for invalid in [
            "1px",
            "0 0 -1px red",
            "0 0 red 1px",
            "0 0 1px 1px 1px",
            "0 0 red blue",
            "10% 0",
            "inset inset 0 0",
        ] {
            assert_eq!(BoxShadow::parse_list(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn filters_parse_lists_defaults_and_limits() {
        use FilterFunction as F;
        assert_eq!(
            F::parse_list("blur(4px)grayscale(150%) brightness(1.5) hue-rotate(180deg)"),
            Some(vec![
                F::Blur(Length::Px(4.0)),
                F::Grayscale(1.0),
                F::Brightness(1.5),
                F::HueRotate(std::f32::consts::PI),
            ])
        );
        assert_eq!(F::parse_list("invert()"), Some(vec![F::Invert(1.0)]));
        assert!(matches!(
            F::parse_list("drop-shadow(rgb(1, 2, 3) 1px 2px 3px)").unwrap()[0],
            F::DropShadow { color: Some(_), .. }
        ));
        for invalid in [
            "blur(-1px)",
            "blur(1%)",
            "sepia(-1)",
            "url(#f)",
            "blur",
            "drop-shadow(inset 0 0)",
            "",
        ] {
            assert_eq!(F::parse_list(invalid), None, "{invalid}");
        }
    }
}
