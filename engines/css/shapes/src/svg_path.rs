//! SVG path data strings (`path("M 0 0 L 10 10")`, the `d` property), parsed byte by byte
//! as SVG path grammar wants and serialized one command per item, numbers as Stylo writes
//! `CSSFloat`s.
//!
//! Ported from Stylo `values/specified/svg_path.rs` (`SVGPathData::parse_bytes`,
//! `PathParser`, `parse_number`, `PathCommand::to_css_for_svg`), MPL-2.0. Relative
//! commands stay relative, implicit commands after a moveto become explicit linetos, and
//! each command is written with its letter and space-separated numbers.
use crate::parse::number;

/// A byte cursor (Stylo's `Peekable<Cloned<slice::Iter<u8>>>`).
struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bytes<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.peek();
        if b.is_some() {
            self.at += 1;
        }
        b
    }

    /// Skips whitespace; whether input remains.
    fn skip_wsp(&mut self) -> bool {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1;
        }
        self.peek().is_some()
    }

    /// Skips whitespace and at most one comma; whether input remains.
    fn skip_comma_wsp(&mut self) -> bool {
        if !self.skip_wsp() {
            return false;
        }
        if self.peek() != Some(b',') {
            return true;
        }
        self.at += 1;
        self.skip_wsp()
    }

    /// Stylo's `parse_number`: sign, digits, fraction, exponent, as an `f32` clamped to
    /// its range.
    fn number(&mut self) -> Result<f32, ()> {
        let mut sign = 1.0;
        if let Some(s @ (b'+' | b'-')) = self.peek() {
            self.at += 1;
            if s == b'-' {
                sign = -1.0;
            }
        }
        let mut integral: f64 = 0.0;
        let got_dot = if self.peek() != Some(b'.') {
            if !self.peek().is_some_and(|n| n.is_ascii_digit()) {
                return Err(());
            }
            while let Some(d) = self.peek().filter(u8::is_ascii_digit) {
                self.at += 1;
                integral = integral * 10.0 + f64::from(d - b'0');
            }
            self.peek() == Some(b'.')
        } else {
            true
        };
        let mut fractional: f64 = 0.0;
        if got_dot {
            self.at += 1;
            if !self.peek().is_some_and(|n| n.is_ascii_digit()) {
                return Err(());
            }
            let mut factor = 0.1;
            while let Some(d) = self.peek().filter(u8::is_ascii_digit) {
                self.at += 1;
                fractional += f64::from(d - b'0') * factor;
                factor *= 0.1;
            }
        }
        let mut value = sign * (integral + fractional);
        if let Some(b'E' | b'e') = self.peek() {
            self.at += 1;
            let mut exp_sign = 1.0;
            if let Some(s @ (b'+' | b'-')) = self.peek() {
                self.at += 1;
                if s == b'-' {
                    exp_sign = -1.0;
                }
            }
            let mut exp: f64 = 0.0;
            while let Some(d) = self.peek().filter(u8::is_ascii_digit) {
                self.at += 1;
                exp = exp * 10.0 + f64::from(d - b'0');
            }
            value *= f64::powf(10.0, exp * exp_sign);
        }
        if value.is_finite() {
            Ok(value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32)
        } else {
            Err(())
        }
    }

    /// A coordinate pair, serialized `x y`.
    fn coord(&mut self) -> Result<String, ()> {
        let x = self.number()?;
        self.skip_comma_wsp();
        let y = self.number()?;
        Ok(format!("{} {}", number(x), number(y)))
    }

    /// An arc flag: `0` or `1`.
    fn flag(&mut self) -> Result<String, ()> {
        match self.next() {
            Some(c @ (b'0' | b'1')) => Ok(char::from(c).to_string()),
            _ => Err(()),
        }
    }
}

/// What one command's arguments are.
#[derive(Clone, Copy)]
enum Args {
    /// One coordinate pair (`M L T`).
    Point,
    /// One number (`H V`).
    Axis,
    /// Two pairs (`S Q`).
    TwoPoints,
    /// Three pairs (`C`).
    ThreePoints,
    /// Radii, rotation, size and sweep flags, end point (`A`).
    Arc,
}

impl Args {
    fn of(command: u8) -> Option<Args> {
        Some(match command.to_ascii_uppercase() {
            b'L' | b'T' => Args::Point,
            b'H' | b'V' => Args::Axis,
            b'S' | b'Q' => Args::TwoPoints,
            b'C' => Args::ThreePoints,
            b'A' => Args::Arc,
            _ => return None,
        })
    }

    /// The arguments of one command, serialized space-separated.
    fn parse(self, b: &mut Bytes<'_>) -> Result<String, ()> {
        match self {
            Args::Point => b.coord(),
            Args::Axis => b.number().map(number),
            Args::TwoPoints | Args::ThreePoints => {
                let count = if matches!(self, Args::TwoPoints) {
                    2
                } else {
                    3
                };
                let mut parts = vec![b.coord()?];
                for _ in 1..count {
                    b.skip_comma_wsp();
                    parts.push(b.coord()?);
                }
                Ok(parts.join(" "))
            }
            Args::Arc => {
                let radii = b.coord()?;
                b.skip_comma_wsp();
                let rotate = number(b.number()?);
                b.skip_comma_wsp();
                let size = b.flag()?;
                b.skip_comma_wsp();
                let sweep = b.flag()?;
                b.skip_comma_wsp();
                let point = b.coord()?;
                Ok(format!("{radii} {rotate} {size} {sweep} {point}"))
            }
        }
    }
}

struct PathParser<'a> {
    b: Bytes<'a>,
    path: Vec<String>,
}

impl PathParser<'_> {
    /// Stylo's `parse_arguments!`: repeated argument groups of one command.
    fn arguments(&mut self, letter: u8, args: Args) -> Result<(), ()> {
        loop {
            let parsed = args.parse(&mut self.b)?;
            self.path.push(format!("{} {parsed}", char::from(letter)));
            if !self.b.skip_wsp() || self.b.peek().is_none_or(|c| c.is_ascii_alphabetic()) {
                return Ok(());
            }
            self.b.skip_comma_wsp();
        }
    }

    fn subpath(&mut self) -> Result<(), ()> {
        self.moveto()?;
        loop {
            self.b.skip_wsp();
            let Some(command) = self.b.peek().filter(|&m| m != b'M' && m != b'm') else {
                return Ok(());
            };
            self.b.at += 1;
            self.b.skip_wsp();
            if command == b'Z' || command == b'z' {
                self.path.push("Z".into());
                continue;
            }
            let args = Args::of(command).ok_or(())?;
            self.arguments(command, args)?;
        }
    }

    fn moveto(&mut self) -> Result<(), ()> {
        let command = match self.b.next() {
            Some(c @ (b'M' | b'm')) => c,
            _ => return Err(()),
        };
        self.b.skip_wsp();
        let point = self.b.coord()?;
        self.path.push(format!("{} {point}", char::from(command)));
        if !self.b.skip_wsp() || self.b.peek().is_none_or(|c| c.is_ascii_alphabetic()) {
            return Ok(());
        }
        self.b.skip_comma_wsp();
        // Further coordinate pairs are implicit linetos.
        let line = if command == b'M' { b'L' } else { b'l' };
        self.arguments(line, Args::Point)
    }
}

/// Parses SVG path data; the serialized commands, or `None` on an error. An empty path is
/// valid only when `allow_empty` (the `d` property; `path()` shapes reject it).
pub(crate) fn path_data(data: &str, allow_empty: bool) -> Option<String> {
    let mut parser = PathParser {
        b: Bytes {
            bytes: data.as_bytes(),
            at: 0,
        },
        path: Vec::new(),
    };
    while parser.b.skip_wsp() {
        parser.subpath().ok()?;
    }
    if parser.path.is_empty() && !allow_empty {
        return None;
    }
    Some(parser.path.join(" "))
}
