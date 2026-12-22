//! Absolute colors: color spaces, the resolution of an absolute color function at parse
//! time, and the serialization of the result.
//!
//! Ported from Stylo `color/mod.rs` (`ColorSpace`, `AbsoluteColor`), `color/to_css.rs`,
//! `color/color_function.rs` (`to_absolute_color`) and `color/convert.rs` (the HSL and HWB
//! conversions to sRGB) (MPL-2.0). Specified values only convert HSL and HWB to sRGB; the
//! other conversions (XYZ matrices, the `rec2020` transfer function) run at computed-value
//! time and are not needed here.
use super::component::{Channels, RGB, Value, XYZ};
use super::function::{ColorFunction, Function};
use cssparser::ToCss;
use cssparser::color::{clamp_floor_256_f32, clamp_unit_f32, serialize_color_alpha};

/// A color space (Stylo `ColorSpace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ColorSpace {
    Srgb,
    Hsl,
    Hwb,
    Lab,
    Lch,
    Oklab,
    Oklch,
    SrgbLinear,
    DisplayP3,
    DisplayP3Linear,
    A98Rgb,
    ProphotoRgb,
    Rec2020,
    XyzD50,
    XyzD65,
}

const SPACES: &[(&str, ColorSpace)] = &[
    ("srgb", ColorSpace::Srgb),
    ("hsl", ColorSpace::Hsl),
    ("hwb", ColorSpace::Hwb),
    ("lab", ColorSpace::Lab),
    ("lch", ColorSpace::Lch),
    ("oklab", ColorSpace::Oklab),
    ("oklch", ColorSpace::Oklch),
    ("srgb-linear", ColorSpace::SrgbLinear),
    ("display-p3", ColorSpace::DisplayP3),
    ("display-p3-linear", ColorSpace::DisplayP3Linear),
    ("a98-rgb", ColorSpace::A98Rgb),
    ("prophoto-rgb", ColorSpace::ProphotoRgb),
    ("rec2020", ColorSpace::Rec2020),
    ("xyz-d50", ColorSpace::XyzD50),
    ("xyz-d65", ColorSpace::XyzD65),
];

impl ColorSpace {
    /// The serialized name.
    pub(super) fn name(self) -> &'static str {
        SPACES
            .iter()
            .find(|(_, space)| *space == self)
            .map_or("", |(name, _)| name)
    }

    /// Any color space, with `xyz` as `xyz-d65` (Stylo `ColorSpace::parse`).
    pub(super) fn parse(ident: &str) -> Option<Self> {
        if ident.eq_ignore_ascii_case("xyz") {
            return Some(ColorSpace::XyzD65);
        }
        SPACES
            .iter()
            .find(|(name, _)| ident.eq_ignore_ascii_case(name))
            .map(|(_, space)| *space)
    }

    /// A `<predefined-color-space>` of `color()` (cssparser `PredefinedColorSpace`).
    pub(super) fn parse_predefined(ident: &str) -> Option<Self> {
        Self::parse(ident).filter(|space| space.is_rgb_or_xyz_like())
    }

    pub(super) fn is_polar(self) -> bool {
        matches!(
            self,
            ColorSpace::Hsl | ColorSpace::Hwb | ColorSpace::Lch | ColorSpace::Oklch
        )
    }

    fn is_rgb_or_xyz_like(self) -> bool {
        !self.is_polar() && !matches!(self, ColorSpace::Lab | ColorSpace::Oklab)
    }

    /// The channel keywords of a relative `color()` in this space.
    pub(super) fn channel_keywords(self) -> Channels {
        match self {
            ColorSpace::XyzD50 | ColorSpace::XyzD65 => XYZ,
            _ => RGB,
        }
    }
}

/// An absolute color (Stylo `AbsoluteColor`): three components and an alpha, any of them
/// possibly `none`, and whether it is in the legacy `rgb()` syntax.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct AbsoluteColor {
    components: [f32; 3],
    alpha: f32,
    space: ColorSpace,
    /// Which of the components, then the alpha, are `none`.
    none: [bool; 4],
    legacy: bool,
}

/// Stylo `values::normalize`: NaN as 0.
fn normalize(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v }
}

/// Normalize a hue into [0, 360).
fn normalize_hue(hue: f32) -> f32 {
    hue - 360. * (hue / 360.).floor()
}

impl AbsoluteColor {
    /// Stylo `AbsoluteColor::new`, with its lightness, chroma and alpha clamping.
    fn new(space: ColorSpace, c: [Option<f32>; 3], alpha: Option<f32>) -> Self {
        let none = [
            c[0].is_none(),
            c[1].is_none(),
            c[2].is_none(),
            alpha.is_none(),
        ];
        let mut components = c.map(|v| v.unwrap_or(0.0));
        match space {
            ColorSpace::Lab | ColorSpace::Lch => components[0] = components[0].clamp(0.0, 100.0),
            ColorSpace::Oklab | ColorSpace::Oklch => components[0] = components[0].clamp(0.0, 1.0),
            _ => {}
        }
        if matches!(space, ColorSpace::Lch | ColorSpace::Oklch) {
            components[1] = components[1].max(0.0);
        }
        Self {
            components,
            alpha: alpha.unwrap_or(0.0).clamp(0.0, 1.0),
            space,
            none,
            legacy: false,
        }
    }

    /// An sRGB color in the legacy syntax, from 8-bit channels.
    pub(super) fn srgb_legacy(r: u8, g: u8, b: u8, alpha: f32) -> Self {
        let to_unit = |v: u8| Some(v as f32 / 255.0);
        let mut color = Self::new(
            ColorSpace::Srgb,
            [to_unit(r), to_unit(g), to_unit(b)],
            Some(alpha),
        );
        color.legacy = true;
        color
    }

    fn component(&self, i: usize) -> Option<f32> {
        (!self.none[i]).then_some(self.components[i])
    }

    fn alpha(&self) -> Option<f32> {
        (!self.none[3]).then_some(self.alpha)
    }

    /// An HSL or HWB color converted to sRGB in the legacy syntax (Stylo
    /// `into_srgb_legacy`, which drops every `none`).
    fn into_srgb_legacy(self) -> Self {
        let c = self.components.map(normalize);
        let rgb = match self.space {
            ColorSpace::Hsl => hsl_to_rgb(c),
            ColorSpace::Hwb => hwb_to_rgb(c),
            _ => c,
        };
        let nan_to_none = |v: f32| (!v.is_nan()).then_some(v);
        let mut color = Self::new(ColorSpace::Srgb, rgb.map(nan_to_none), self.alpha());
        color.none = [false; 4];
        color.legacy = true;
        color
    }

    /// Serialize as Stylo's `AbsoluteColor::to_css`.
    pub(super) fn serialize(self) -> String {
        let mut out = String::new();
        match self.space {
            ColorSpace::Srgb if self.legacy => {
                // The legacy syntax has no `none`: a `none` alpha is written as 0.
                out.push_str(if self.alpha != 1.0 { "rgba(" } else { "rgb(" });
                let [r, g, b] = self.components.map(clamp_unit_f32);
                out.push_str(&format!("{r}, {g}, {b}"));
                let _ = serialize_color_alpha(&mut out, Some(self.alpha), true);
                out.push(')');
            }
            ColorSpace::Hsl | ColorSpace::Hwb => {
                // Only reached in the legacy syntax: relative colors are not resolved.
                return self.into_srgb_legacy().serialize();
            }
            ColorSpace::Lab | ColorSpace::Lch | ColorSpace::Oklab | ColorSpace::Oklch => {
                out.push_str(match self.space {
                    ColorSpace::Lab => "lab(",
                    ColorSpace::Lch => "lch(",
                    ColorSpace::Oklab => "oklab(",
                    _ => "oklch(",
                });
                self.write_components(&mut out);
            }
            _ => {
                out.push_str("color(");
                out.push_str(self.space.name());
                out.push(' ');
                self.write_components(&mut out);
            }
        }
        out
    }

    /// The three components, the alpha and the closing parenthesis of the modern syntax.
    fn write_components(&self, out: &mut String) {
        for i in 0..3 {
            if i > 0 {
                out.push(' ');
            }
            write_modern_component(out, self.component(i));
        }
        let _ = serialize_color_alpha(out, self.alpha(), false);
        out.push(')');
    }
}

/// Stylo `ModernComponent`: `none`, a number, or a non-finite value through `calc()`.
fn write_modern_component(out: &mut String, value: Option<f32>) {
    match value {
        None => out.push_str("none"),
        Some(v) if v.is_finite() => {
            let _ = v.to_css(out);
        }
        Some(v) if v.is_nan() => out.push_str("calc(NaN)"),
        Some(v) if v.is_sign_negative() => out.push_str("calc(-infinity)"),
        Some(_) => out.push_str("calc(infinity)"),
    }
}

/// Stylo `convert::hsl_to_rgb`: hue in degrees, saturation and lightness in [0, 100].
fn hsl_to_rgb(from: [f32; 3]) -> [f32; 3] {
    fn hue_to_rgb(t1: f32, t2: f32, hue: f32) -> f32 {
        let hue = normalize_hue(hue);
        if hue * 6.0 < 360.0 {
            t1 + (t2 - t1) * hue / 60.0
        } else if hue * 2.0 < 360.0 {
            t2
        } else if hue * 3.0 < 720.0 {
            t1 + (t2 - t1) * (240.0 - hue) / 60.0
        } else {
            t1
        }
    }
    let [hue, saturation, lightness] = from.map(normalize);
    let saturation = saturation / 100.0;
    let lightness = lightness / 100.0;
    let t2 = if lightness <= 0.5 {
        lightness * (saturation + 1.0)
    } else {
        lightness + saturation - lightness * saturation
    };
    let t1 = lightness * 2.0 - t2;
    [
        hue_to_rgb(t1, t2, hue + 120.0),
        hue_to_rgb(t1, t2, hue),
        hue_to_rgb(t1, t2, hue - 120.0),
    ]
}

/// Stylo `convert::hwb_to_rgb`: hue in degrees, whiteness and blackness in [0, 100].
fn hwb_to_rgb(from: [f32; 3]) -> [f32; 3] {
    let [hue, whiteness, blackness] = from.map(normalize);
    let whiteness = whiteness / 100.0;
    let blackness = blackness / 100.0;
    if whiteness + blackness >= 1.0 {
        let gray = whiteness / (whiteness + blackness);
        return [gray; 3];
    }
    let x = 1.0 - whiteness - blackness;
    hsl_to_rgb([hue, 100.0, 50.0]).map(|v| v * x + whiteness)
}

/// Resolve a color function without an origin color to an absolute color (Stylo
/// `ColorFunction::to_absolute_color`), if its components are known at parse time.
pub(super) fn resolve(function: &ColorFunction) -> Result<AbsoluteColor, ()> {
    let [c0, c1, c2] = &function.channels;
    let (c0, c1, c2) = (c0.resolve()?, c1.resolve()?, c2.resolve()?);
    let alpha = function
        .alpha
        .resolve()?
        .map(|v| normalize(v.to_number(1.0)).clamp(0.0, 1.0));
    let hue = |v: Option<Value>| v.map(|v| normalize_hue(v.to_number(1.0)));
    let scaled = |v: Option<Value>, basis: f32| v.map(|v| v.to_number(basis));
    // HSL and HWB without an origin keep the legacy `rgb()` serialization, so their
    // percentages are clamped into [0, 100].
    let clamped = |v: Option<Value>| v.map(|v| v.to_number(100.0).clamp(0.0, 100.0));
    Ok(match function.function {
        Function::Rgb => {
            let channel = |v: Option<Value>| {
                v.map(|v| clamp_floor_256_f32(v.to_number(255.0)) as f32 / 255.0)
            };
            let mut color = AbsoluteColor::new(
                ColorSpace::Srgb,
                [channel(c0), channel(c1), channel(c2)],
                alpha,
            );
            color.legacy = true;
            color
        }
        Function::Hsl | Function::Hwb => {
            let space = if function.function == Function::Hsl {
                ColorSpace::Hsl
            } else {
                ColorSpace::Hwb
            };
            let mut color = AbsoluteColor::new(space, [hue(c0), clamped(c1), clamped(c2)], alpha);
            color.legacy = true;
            color
        }
        Function::Lab => AbsoluteColor::new(
            ColorSpace::Lab,
            [scaled(c0, 100.0), scaled(c1, 125.0), scaled(c2, 125.0)],
            alpha,
        ),
        Function::Lch => AbsoluteColor::new(
            ColorSpace::Lch,
            [scaled(c0, 100.0), scaled(c1, 150.0), hue(c2)],
            alpha,
        ),
        Function::Oklab => AbsoluteColor::new(
            ColorSpace::Oklab,
            [scaled(c0, 1.0), scaled(c1, 0.4), scaled(c2, 0.4)],
            alpha,
        ),
        Function::Oklch => AbsoluteColor::new(
            ColorSpace::Oklch,
            [scaled(c0, 1.0), scaled(c1, 0.4), hue(c2)],
            alpha,
        ),
        Function::Color(space) => AbsoluteColor::new(
            space,
            [scaled(c0, 1.0), scaled(c1, 1.0), scaled(c2, 1.0)],
            alpha,
        ),
        // `alpha()` always has an origin, so it is never resolved here.
        Function::Alpha => AbsoluteColor::new(ColorSpace::Srgb, [None; 3], alpha),
    })
}
