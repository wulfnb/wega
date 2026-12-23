//! Color functions: `rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`,
//! `color()` and `alpha()`, with or without a relative origin color (`from <color>`).
//!
//! Ported from Stylo `color/parsing.rs` (the function parsers) and `color/color_function.rs`
//! (the `ColorFunction` serialization) (MPL-2.0).
use super::absolute::ColorSpace;
use super::component::{
    self as comp, ALPHA, Component, HSL, HWB, LAB, LCH, NO_CHANNELS, PResult, RGB,
};
use cssparser::{ParseError, Parser};

/// Which color function was parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Function {
    Rgb,
    Hsl,
    Hwb,
    Lab,
    Lch,
    Oklab,
    Oklch,
    /// `color()` in a predefined color space.
    Color(ColorSpace),
    Alpha,
}

/// A parsed color function (Stylo `ColorFunction<SpecifiedColor>`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ColorFunction {
    pub function: Function,
    /// The serialized origin color of a relative color.
    pub origin: Option<String>,
    /// The three channels (all [`Component::AlphaOmitted`] for `alpha()`).
    pub channels: [Component; 3],
    pub alpha: Component,
}

/// Parse the arguments of the color function `name` (Stylo `parse_color_function`).
pub(super) fn parse(name: &str, arguments: &mut Parser) -> PResult<ColorFunction> {
    let origin = parse_origin_color(arguments)?;
    let lower = name.to_ascii_lowercase();
    let color = match lower.as_str() {
        "rgb" | "rgba" => parse_rgb(arguments, origin),
        "hsl" | "hsla" => parse_hsl(arguments, origin),
        "hwb" => parse_polar_rgb(arguments, origin, Function::Hwb, HWB),
        "lab" => parse_lab_like(arguments, origin, Function::Lab),
        "lch" => parse_lch_like(arguments, origin, Function::Lch),
        "oklab" => parse_lab_like(arguments, origin, Function::Oklab),
        "oklch" => parse_lch_like(arguments, origin, Function::Oklch),
        "color" => parse_color_with_color_space(arguments, origin),
        // `layout.css.alpha-color-function.enabled` is true.
        "alpha" => parse_relative_alpha(arguments, origin),
        _ => Err(ParseError::unexpected_token()),
    }?;
    arguments.expect_exhausted()?;
    Ok(color)
}

/// `from <color>`, or nothing.
fn parse_origin_color(arguments: &mut Parser) -> PResult<Option<String>> {
    if arguments
        .try_parse(|p| p.expect_ident_matching("from"))
        .is_err()
    {
        return Ok(None);
    }
    super::parse_color(arguments).map(Some)
}

/// The allowed channel keywords: `channels` for a relative color, none otherwise.
fn channels_for(origin: &Option<String>, channels: comp::Channels) -> comp::Channels {
    if origin.is_some() {
        channels
    } else {
        NO_CHANNELS
    }
}

fn parse_rgb(arguments: &mut Parser, origin: Option<String>) -> PResult<ColorFunction> {
    let channels = channels_for(&origin, RGB);
    let red = comp::number_or_percentage(arguments, true, channels)?;

    // A first component that is not `none` followed by a comma starts the legacy syntax,
    // which has no origin color.
    let is_legacy_syntax =
        origin.is_none() && !red.is_none() && arguments.try_parse(|p| p.expect_comma()).is_ok();

    let (green, blue, alpha) = if is_legacy_syntax {
        let (green, blue) = if red.could_be_percentage() {
            let green = comp::percentage(arguments, false, channels)?;
            arguments.expect_comma()?;
            (green, comp::percentage(arguments, false, channels)?)
        } else {
            let green = comp::number(arguments, false, channels)?;
            arguments.expect_comma()?;
            (green, comp::number(arguments, false, channels)?)
        };
        (green, blue, comp::legacy_alpha(arguments)?)
    } else {
        let green = comp::number_or_percentage(arguments, true, channels)?;
        let blue = comp::number_or_percentage(arguments, true, channels)?;
        (green, blue, comp::modern_alpha(arguments, channels)?)
    };
    Ok(ColorFunction {
        function: Function::Rgb,
        origin,
        channels: [red, green, blue],
        alpha,
    })
}

fn parse_hsl(arguments: &mut Parser, origin: Option<String>) -> PResult<ColorFunction> {
    let channels = channels_for(&origin, HSL);
    let hue = comp::number_or_angle(arguments, true, channels)?;

    // As for `rgb()`: a hue that is not `none` followed by a comma is the legacy syntax.
    let is_legacy_syntax =
        origin.is_none() && !hue.is_none() && arguments.try_parse(|p| p.expect_comma()).is_ok();

    let (saturation, lightness, alpha) = if is_legacy_syntax {
        let saturation = comp::percentage(arguments, false, channels)?;
        arguments.expect_comma()?;
        let lightness = comp::percentage(arguments, false, channels)?;
        (saturation, lightness, comp::legacy_alpha(arguments)?)
    } else {
        let saturation = comp::number_or_percentage(arguments, true, channels)?;
        let lightness = comp::number_or_percentage(arguments, true, channels)?;
        (
            saturation,
            lightness,
            comp::modern_alpha(arguments, channels)?,
        )
    };
    Ok(ColorFunction {
        function: Function::Hsl,
        origin,
        channels: [hue, saturation, lightness],
        alpha,
    })
}

/// `hwb()`: a hue then two numbers or percentages, modern syntax only.
fn parse_polar_rgb(
    arguments: &mut Parser,
    origin: Option<String>,
    function: Function,
    channels: comp::Channels,
) -> PResult<ColorFunction> {
    let channels = channels_for(&origin, channels);
    let hue = comp::number_or_angle(arguments, true, channels)?;
    let whiteness = comp::number_or_percentage(arguments, true, channels)?;
    let blackness = comp::number_or_percentage(arguments, true, channels)?;
    let alpha = comp::modern_alpha(arguments, channels)?;
    Ok(ColorFunction {
        function,
        origin,
        channels: [hue, whiteness, blackness],
        alpha,
    })
}

fn parse_lab_like(
    arguments: &mut Parser,
    origin: Option<String>,
    function: Function,
) -> PResult<ColorFunction> {
    let channels = channels_for(&origin, LAB);
    let lightness = comp::number_or_percentage(arguments, true, channels)?;
    let a = comp::number_or_percentage(arguments, true, channels)?;
    let b = comp::number_or_percentage(arguments, true, channels)?;
    let alpha = comp::modern_alpha(arguments, channels)?;
    Ok(ColorFunction {
        function,
        origin,
        channels: [lightness, a, b],
        alpha,
    })
}

fn parse_lch_like(
    arguments: &mut Parser,
    origin: Option<String>,
    function: Function,
) -> PResult<ColorFunction> {
    let channels = channels_for(&origin, LCH);
    let lightness = comp::number_or_percentage(arguments, true, channels)?;
    let chroma = comp::number_or_percentage(arguments, true, channels)?;
    let hue = comp::number_or_angle(arguments, true, channels)?;
    let alpha = comp::modern_alpha(arguments, channels)?;
    Ok(ColorFunction {
        function,
        origin,
        channels: [lightness, chroma, hue],
        alpha,
    })
}

/// `color(<predefined-color-space> c1 c2 c3 [/ alpha])`.
fn parse_color_with_color_space(
    arguments: &mut Parser,
    origin: Option<String>,
) -> PResult<ColorFunction> {
    let space = ColorSpace::parse_predefined(arguments.expect_ident()?)
        .ok_or_else(ParseError::unexpected_token)?;
    let channels = channels_for(&origin, space.channel_keywords());
    let c1 = comp::number_or_percentage(arguments, true, channels)?;
    let c2 = comp::number_or_percentage(arguments, true, channels)?;
    let c3 = comp::number_or_percentage(arguments, true, channels)?;
    let alpha = comp::modern_alpha(arguments, channels)?;
    Ok(ColorFunction {
        function: Function::Color(space),
        origin,
        channels: [c1, c2, c3],
        alpha,
    })
}

/// `alpha(from <color> / <alpha>)`: the origin and the alpha are required.
fn parse_relative_alpha(arguments: &mut Parser, origin: Option<String>) -> PResult<ColorFunction> {
    let Some(origin) = origin else {
        return Err(ParseError::unexpected_token());
    };
    let alpha = comp::modern_alpha(arguments, ALPHA)?;
    if alpha == Component::AlphaOmitted {
        return Err(ParseError::unexpected_token());
    }
    Ok(ColorFunction {
        function: Function::Alpha,
        origin: Some(origin),
        channels: [const { Component::AlphaOmitted }; 3],
        alpha,
    })
}

impl ColorFunction {
    /// Serialize the function as written (Stylo `ColorFunction::to_css`), which Stylo does
    /// for relative colors: an absolute one is resolved at parse time instead.
    pub(super) fn to_css(&self) -> String {
        let mut out = String::from(match self.function {
            Function::Rgb => "rgb(",
            Function::Hsl => "hsl(",
            Function::Hwb => "hwb(",
            Function::Lab => "lab(",
            Function::Lch => "lch(",
            Function::Oklab => "oklab(",
            Function::Oklch => "oklch(",
            Function::Color(_) => "color(",
            Function::Alpha => "alpha(",
        });
        if let Some(origin) = &self.origin {
            out.push_str("from ");
            out.push_str(origin);
            if self.function != Function::Alpha {
                out.push(' ');
            }
        }
        if let Function::Color(space) = self.function {
            out.push_str(space.name());
            out.push(' ');
        }
        if self.function != Function::Alpha {
            for (i, channel) in self.channels.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                channel.write(&mut out);
            }
        }
        // An alpha of 1 is omitted, but only without an origin (otherwise it differs from
        // the omitted alpha, which is the origin's).
        let omit_alpha = match &self.alpha {
            Component::AlphaOmitted => true,
            Component::Value(v) => self.origin.is_none() && v.to_number(1.0) == 1.0,
            _ => false,
        };
        if !omit_alpha {
            out.push_str(" / ");
            self.alpha.write(&mut out);
        }
        out.push(')');
        out
    }

    /// The serialized specified value: an absolute color function whose components are known
    /// is resolved to an absolute color at parse time, any other is kept as written.
    pub(super) fn to_specified(&self) -> String {
        if self.origin.is_none()
            && let Ok(color) = super::absolute::resolve(self)
        {
            return color.serialize();
        }
        self.to_css()
    }
}
