//! Grid track lists.
use crate::*;
use cssparser::{ParseError, Parser, Token};
type Error = ParseError<()>;

#[derive(Debug, Clone, PartialEq)]
pub enum GridTrack {
    /// A length or percentage, or `auto`.
    Length(Length),
    MinContent,
    MaxContent,
    FitContent(Length),
    Fraction(f64),
    MinMax(Box<GridTrack>, Box<GridTrack>),
    /// `repeat(auto-fill | auto-fit, …)`; expanded once the container width is known.
    AutoRepeat {
        tracks: Vec<GridTrack>,
        fit: bool,
    },
    /// `[a b]`: names of the line before the next track.
    LineNames(Vec<String>),
}

/// `grid-auto-flow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GridAutoFlow {
    pub column: bool,
    pub dense: bool,
}

impl GridAutoFlow {
    pub fn parse(s: &str) -> Option<Self> {
        let lower = s.trim().to_ascii_lowercase();
        let words: Vec<&str> = lower.split_ascii_whitespace().collect();
        let (column, dense) = match words.as_slice() {
            ["row"] => (false, false),
            ["column"] => (true, false),
            ["dense"] | ["row", "dense"] | ["dense", "row"] => (false, true),
            ["column", "dense"] | ["dense", "column"] => (true, true),
            _ => return None,
        };
        Some(Self { column, dense })
    }
}

/// One end of a grid placement (`grid-row-start` and so on).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GridLine {
    #[default]
    Auto,
    Number(i32),
    Span(usize),
    /// The edge of a named area, or the line with this name.
    Name(String),
    /// The nth line with a name.
    NthName(i32, String),
}

impl GridLine {
    pub fn parse(s: &str) -> Option<Self> {
        let (mut number, mut name, mut span) = (None, None, false);
        for word in s.split_ascii_whitespace() {
            if word.eq_ignore_ascii_case("span") && !span {
                span = true;
            } else if word.eq_ignore_ascii_case("auto") {
                return (s.trim().len() == 4).then_some(Self::Auto);
            } else if let Ok(n) = word.parse::<i32>() {
                if n == 0 || number.replace(n.clamp(-1000, 1000)).is_some() {
                    return None;
                }
            } else if word.starts_with(|c: char| c.is_ascii_digit() || "+.\"'(".contains(c))
                || name.replace(word.to_owned()).is_some()
            {
                return None;
            }
        }
        Some(match (span, number, name) {
            // Spanning to a named line is not supported: it spans that many lines.
            (true, n, name) if n.is_some() || name.is_some() => {
                Self::Span(usize::try_from(n.unwrap_or(1)).ok()?)
            }
            (false, Some(n), Some(name)) => Self::NthName(n, name),
            (false, Some(n), None) => Self::Number(n),
            (false, None, Some(name)) => Self::Name(name),
            _ => return None,
        })
    }
}

impl GridTrack {
    pub const AUTO: Self = Self::Length(Length::Auto);
    /// Whether this is a track rather than the names of a line.
    pub fn is_track(&self) -> bool {
        !matches!(self, Self::LineNames(_))
    }
}

pub fn tracks(css: &str) -> Option<Vec<GridTrack>> {
    if css.trim() == "none" {
        return Some(Vec::new());
    }
    track_list(&mut Parser::new(css), 0).ok()
}

pub(crate) fn track_list(p: &mut Parser<'_>, depth: usize) -> Result<Vec<GridTrack>, Error> {
    if depth > 16 {
        return Err(ParseError::unexpected_token());
    }
    let mut out = Vec::new();
    while !p.is_exhausted() {
        let start = p.position();
        match p.next()?.clone() {
            Token::Function(f) if f.eq_ignore_ascii_case("minmax") => {
                out.push(p.parse_nested_block(|p| {
                    let one = |mut tracks: Vec<GridTrack>| match (tracks.pop(), tracks.pop()) {
                        (
                            Some(
                                GridTrack::MinMax(..)
                                | GridTrack::AutoRepeat { .. }
                                | GridTrack::FitContent(_)
                                | GridTrack::LineNames(_),
                            ),
                            _,
                        ) => Err(ParseError::unexpected_token()),
                        (Some(track), None) => Ok(Box::new(track)),
                        _ => Err(ParseError::unexpected_token()),
                    };
                    let min = one(p.parse_until_before(cssparser::Delimiter::Comma, |p| {
                        track_list(p, depth + 1)
                    })?)?;
                    if matches!(*min, GridTrack::Fraction(_)) {
                        return Err(ParseError::unexpected_token());
                    }
                    p.expect_comma()?;
                    let max = one(track_list(p, depth + 1)?)?;
                    Ok(GridTrack::MinMax(min, max))
                })?)
            }
            Token::SquareBracketBlock => {
                let names = p.parse_nested_block(|p| {
                    let mut names = Vec::new();
                    while !p.is_exhausted() {
                        names.push(p.expect_ident()?.to_string());
                    }
                    Ok::<_, Error>(names)
                })?;
                out.push(GridTrack::LineNames(names));
            }
            Token::Ident(ref i) if i.eq_ignore_ascii_case("auto") => out.push(GridTrack::AUTO),
            Token::Ident(ref i) if i.eq_ignore_ascii_case("min-content") => {
                out.push(GridTrack::MinContent)
            }
            Token::Ident(ref i) if i.eq_ignore_ascii_case("max-content") => {
                out.push(GridTrack::MaxContent)
            }
            Token::Function(f) if f.eq_ignore_ascii_case("fit-content") => {
                let limit = p.parse_nested_block(|p| {
                    let start = p.position();
                    consume(p)?;
                    Length::parse(p.slice_from(start).trim())
                        .filter(|l| *l != Length::Auto)
                        .ok_or_else(ParseError::unexpected_token)
                })?;
                out.push(GridTrack::FitContent(limit));
            }
            Token::Function(f)
                if f.eq_ignore_ascii_case("repeat")
                    && p.try_parse(|p| {
                        p.parse_nested_block(|p| {
                            let i = p.expect_ident()?.to_ascii_lowercase();
                            if i == "auto-fill" || i == "auto-fit" {
                                while p.next().is_ok() {}
                                Ok::<(), Error>(())
                            } else {
                                Err(ParseError::unexpected_token())
                            }
                        })
                    })
                    .is_ok() =>
            {
                // `try_parse` above consumed the block on success; re-read it.
                let mut inner = Parser::new(p.slice_from(start));
                let (fit, tracks) = inner.parse_entirely(|p| {
                    p.expect_function()?;
                    p.parse_nested_block(|p| {
                        let fit = p.expect_ident()?.eq_ignore_ascii_case("auto-fit");
                        p.expect_comma()?;
                        Ok::<_, Error>((fit, track_list(p, depth + 1)?))
                    })
                })?;
                out.push(GridTrack::AutoRepeat { tracks, fit });
            }
            Token::Function(f) if f.eq_ignore_ascii_case("repeat") => {
                let repeated = p.parse_nested_block(|p| {
                    let count = p.expect_integer()?;
                    if !(1..=256).contains(&count) {
                        return Err(ParseError::unexpected_token());
                    }
                    p.expect_comma()?;
                    let items = track_list(p, depth + 1)?;
                    if items.len() * count as usize > 256 {
                        return Err(ParseError::unexpected_token());
                    }
                    Ok((0..count).flat_map(|_| items.clone()).collect::<Vec<_>>())
                })?;
                out.extend(repeated);
            }
            Token::Dimension { value, unit, .. }
                if unit.eq_ignore_ascii_case("fr") && value >= 0.0 && value.is_finite() =>
            {
                out.push(GridTrack::Fraction(value as f64))
            }
            token => {
                if matches!(token, Token::Function(_)) {
                    p.parse_nested_block(consume)?;
                }
                out.push(GridTrack::Length(
                    Length::parse(p.slice_from(start).trim())
                        .ok_or_else(ParseError::unexpected_token)?,
                ))
            }
        }
        if out.len() > 256 {
            return Err(ParseError::unexpected_token());
        }
    }
    if out.is_empty() {
        return Err(ParseError::unexpected_token());
    }
    Ok(out)
}

pub fn grid_areas(val: &str) -> Option<Vec<Vec<String>>> {
    if val.trim() == "none" {
        return Some(Vec::new());
    }
    let mut rows = Vec::new();
    let mut rest = val;
    while let Some(open) = rest.find(['"', '\'']) {
        let quote = rest.as_bytes()[open] as char;
        let after = &rest[open + 1..];
        let close = after.find(quote)?;
        rows.push(
            after[..close]
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        );
        rest = &after[close + 1..];
    }
    let width = rows.first().map_or(0, Vec::len);
    (width > 0 && rows.iter().all(|r| r.len() == width) && rows.len() <= 256 && width <= 256)
        .then_some(rows)
}
