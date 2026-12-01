//! Grid templates: track lists (`grid-template-rows`/`-columns`), implicit tracks
//! (`grid-auto-rows`/`-columns`) and `grid-template-areas`.
//!
//! Ported from Stylo `values/specified/grid.rs`, `values/generics/grid.rs` (`TrackList`,
//! `TrackRepeat`, `TrackSize`, `TrackBreadth`, `ImplicitGridTracks`) and
//! `values/specified/position.rs` (`TemplateAreas`) (MPL-2.0). `subgrid` and `masonry` are
//! behind preferences the Servo build leaves off, so they are invalid here as in Stylo.
use super::{
    CalcKind, MATH_FUNCTIONS, Specified, components, custom_ident, idents_raw, length_percentage,
    math_function, single_token,
};
use cssparser::{Parser, ToCss, Token};

/// A failure while parsing: invalid, or a part not ported yet.
enum Fail {
    Invalid,
    Unported,
}

type R<T> = Result<T, Fail>;

fn into_specified(result: R<String>) -> Specified {
    match result {
        Ok(value) => Specified::Parsed(Some(value)),
        Err(Fail::Invalid) => Specified::Parsed(None),
        Err(Fail::Unported) => Specified::Unported,
    }
}

/// A non-negative `<length-percentage>`, math functions included.
fn length(part: &str) -> R<String> {
    let parsed = match single_token(part) {
        Some(Token::Function(name))
            if MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)) =>
        {
            math_function(part, CalcKind::LengthPercentage)
        }
        // `var()`, `anchor()` and the like.
        Some(Token::Function(_)) => return Err(Fail::Invalid),
        _ => length_percentage(part, &[], false, true),
    };
    match parsed {
        Specified::Parsed(Some(value)) => Ok(value),
        Specified::Parsed(None) => Err(Fail::Invalid),
        Specified::Unported if matches!(single_token(part), Some(Token::Function(_))) => {
            Err(Fail::Unported)
        }
        // Unknown units and keywords.
        Specified::Unported => Err(Fail::Invalid),
    }
}

/// How a `<track-breadth>` parsed.
#[derive(PartialEq)]
enum Breadth {
    Length,
    Flex,
    Keyword,
}

/// A `<track-breadth>`, or an `<inflexible-breadth>` without `flex`.
fn breadth(part: &str, flex: bool) -> R<(String, Breadth)> {
    match single_token(part) {
        Some(Token::Ident(word)) => {
            let word = word.to_ascii_lowercase();
            return match word.as_str() {
                "auto" | "min-content" | "max-content" => Ok((word, Breadth::Keyword)),
                _ => Err(Fail::Invalid),
            };
        }
        Some(Token::Dimension { value, unit, .. }) if unit.eq_ignore_ascii_case("fr") => {
            return if flex && value.is_sign_positive() {
                Ok((format!("{}fr", value.to_css_string()), Breadth::Flex))
            } else {
                Err(Fail::Invalid)
            };
        }
        _ => {}
    }
    length(part).map(|v| (v, Breadth::Length))
}

/// The lowercase name and the comma-separated arguments of a function component.
fn function(part: &str) -> Option<(String, Vec<String>)> {
    let mut parser = Parser::new(part);
    let Ok(Token::Function(name)) = parser.next().cloned() else {
        return None;
    };
    let args = parser
        .parse_nested_block(|p| {
            p.parse_comma_separated(|p| {
                let start = p.position();
                while p.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(p.slice_from(start).trim().to_owned())
            })
        })
        .unwrap_or_default();
    parser
        .is_exhausted()
        .then(|| (name.to_ascii_lowercase(), args))
}

/// A `<track-size>` and whether it is a `<fixed-size>`.
fn track_size(part: &str) -> R<(String, bool)> {
    match function(part) {
        Some((name, args)) if name == "minmax" => {
            let [min, max] = args.as_slice() else {
                return Err(Fail::Invalid);
            };
            let (min, min_kind) = breadth(min, false)?;
            let (max, max_kind) = breadth(max, true)?;
            let fixed = min_kind == Breadth::Length || max_kind == Breadth::Length;
            // `minmax(auto, <flex>)` is the same as `<flex>`.
            if min == "auto" && max_kind == Breadth::Flex {
                return Ok((max, fixed));
            }
            Ok((format!("minmax({min}, {max})"), fixed))
        }
        Some((name, args)) if name == "fit-content" => match args.as_slice() {
            [arg] => Ok((format!("fit-content({})", length(arg)?), false)),
            _ => Err(Fail::Invalid),
        },
        _ => breadth(part, true).map(|(v, kind)| (v, kind == Breadth::Length)),
    }
}

/// `[<custom-ident>*]`, or `None` if `part` is not a bracket block.
fn line_names(part: &str) -> Option<R<Vec<String>>> {
    let inner = part.strip_prefix('[')?;
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    let Some(words) = idents_raw(inner) else {
        return Some(Err(Fail::Invalid));
    };
    let names: Option<Vec<String>> = words
        .iter()
        .map(|w| custom_ident(w, &["span", "auto"]))
        .collect();
    Some(names.ok_or(Fail::Invalid))
}

fn names_css(names: &[String]) -> String {
    format!("[{}]", names.join(" "))
}

/// The kind of a `repeat()`.
#[derive(PartialEq)]
enum Repeat {
    Auto,
    Normal,
    Fixed,
}

/// `repeat(<count>, [<line-names>? <track-size>]+ <line-names>?)`.
fn repeat(args: &[String]) -> R<(String, Repeat)> {
    let [count, tracks] = args else {
        return Err(Fail::Invalid);
    };
    let count = match single_token(count) {
        Some(Token::Number {
            int_value: Some(n), ..
        }) if n >= 1 => n.to_string(),
        Some(Token::Ident(word))
            if word.eq_ignore_ascii_case("auto-fill") || word.eq_ignore_ascii_case("auto-fit") =>
        {
            word.to_ascii_lowercase()
        }
        Some(Token::Function(_)) => return Err(Fail::Unported),
        _ => return Err(Fail::Invalid),
    };
    let auto = count.starts_with("auto");
    let mut kind = if auto { Repeat::Auto } else { Repeat::Fixed };
    let parts = components(tracks).ok_or(Fail::Invalid)?;
    let mut parts = parts.iter().peekable();
    let mut out = format!("repeat({count}, ");
    let mut sizes = 0;
    loop {
        let names = match parts.peek().and_then(|p| line_names(p)) {
            Some(names) => {
                parts.next();
                names?
            }
            None => Vec::new(),
        };
        let size = match parts.peek() {
            Some(part) => match track_size(part) {
                Ok(size) => Some(size),
                Err(Fail::Unported) => return Err(Fail::Unported),
                Err(Fail::Invalid) => None,
            },
            None => None,
        };
        let Some((size, fixed)) = size else {
            if sizes == 0 || parts.next().is_some() {
                return Err(Fail::Invalid);
            }
            if !names.is_empty() {
                out.push(' ');
                out.push_str(&names_css(&names));
            }
            break;
        };
        parts.next();
        if !fixed {
            if auto {
                return Err(Fail::Invalid);
            }
            kind = Repeat::Normal;
        }
        if sizes > 0 {
            out.push(' ');
        }
        if !names.is_empty() {
            out.push_str(&names_css(&names));
            out.push(' ');
        }
        out.push_str(&size);
        sizes += 1;
    }
    out.push(')');
    Ok((out, kind))
}

/// A `<track-list>` or `<auto-track-list>` (Stylo `TrackList`).
fn track_list(value: &str) -> R<String> {
    let parts = components(value).ok_or(Fail::Invalid)?;
    let mut parts = parts.iter().peekable();
    // Each value with the line names before it, then the final line names.
    let mut values: Vec<(Vec<String>, String)> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut auto_repeat = None;
    let mut not_fixed = false;
    loop {
        // One `<line-names>` per track: `[a] [b]` is invalid.
        if let Some(names) = parts.peek().and_then(|p| line_names(p)) {
            parts.next();
            current.extend(names?);
        }
        let Some(part) = parts.peek() else { break };
        match track_size(part) {
            Ok((size, fixed)) => {
                if !fixed {
                    not_fixed = true;
                    if auto_repeat.is_some() {
                        return Err(Fail::Invalid);
                    }
                }
                values.push((std::mem::take(&mut current), size));
                parts.next();
                continue;
            }
            Err(Fail::Unported) => return Err(Fail::Unported),
            Err(Fail::Invalid) => {}
        }
        let Some((name, args)) = function(part) else {
            break;
        };
        if name != "repeat" {
            break;
        }
        let (css, kind) = repeat(&args)?;
        match kind {
            Repeat::Normal => {
                not_fixed = true;
                if auto_repeat.is_some() {
                    return Err(Fail::Invalid);
                }
            }
            Repeat::Auto => {
                if auto_repeat.is_some() || not_fixed {
                    return Err(Fail::Invalid);
                }
                auto_repeat = Some(values.len());
            }
            Repeat::Fixed => {}
        }
        values.push((std::mem::take(&mut current), css));
        parts.next();
    }
    if parts.next().is_some() || values.is_empty() {
        return Err(Fail::Invalid);
    }
    let mut out = String::new();
    for (i, (names, value)) in values.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if !names.is_empty() {
            out.push_str(&names_css(names));
            out.push(' ');
        }
        out.push_str(value);
    }
    if !current.is_empty() {
        out.push(' ');
        out.push_str(&names_css(&current));
    }
    Ok(out)
}

/// `grid-template-rows` / `grid-template-columns`: `none` or a track list.
pub fn grid_template(value: &str) -> Specified {
    if let Some(Token::Ident(word)) = single_token(value)
        && word.eq_ignore_ascii_case("none")
    {
        return Specified::Parsed(Some("none".into()));
    }
    into_specified(track_list(value))
}

/// `grid-auto-rows` / `grid-auto-columns`: one or more track sizes; a single `auto` is
/// the initial value.
pub fn implicit_tracks(value: &str) -> Specified {
    let Some(parts) = components(value) else {
        return Specified::Parsed(None);
    };
    if parts.is_empty() {
        return Specified::Parsed(None);
    }
    let sizes: R<Vec<String>> = parts.iter().map(|p| track_size(p).map(|s| s.0)).collect();
    into_specified(sizes.map(|s| s.join(" ")))
}

/// Whitespace in a template areas string (HTML space characters).
const SPACES: &[char] = &[' ', '\t', '\n', '\u{c}', '\r'];

fn is_name_code_point(c: char) -> bool {
    c.is_ascii_alphanumeric() || c >= '\u{80}' || c == '_' || c == '-'
}

/// A named area being built: name, columns and rows as `[start, end)`.
struct Area {
    name: String,
    columns: (u32, u32),
    rows: (u32, u32),
}

/// One row of `grid-template-areas`, checked against the areas so far and simplified.
fn area_row(string: &str, row: u32, areas: &mut Vec<Area>) -> Option<(String, u32)> {
    let mut simplified = Vec::new();
    let mut current: Option<usize> = None;
    let mut column = 0;
    let mut rest = string;
    loop {
        rest = rest.trim_start_matches(SPACES);
        if rest.is_empty() {
            break;
        }
        column += 1;
        if rest.starts_with('.') {
            rest = rest.trim_start_matches('.');
            if let Some(index) = current.take()
                && areas[index].columns.1 != column
            {
                return None;
            }
            simplified.push(".".to_owned());
            continue;
        }
        if !rest.starts_with(is_name_code_point) {
            return None;
        }
        let len = rest.find(|c| !is_name_code_point(c)).unwrap_or(rest.len());
        let name = &rest[..len];
        rest = &rest[len..];
        simplified.push(name.to_owned());
        if let Some(index) = current {
            if areas[index].name == name {
                if areas[index].rows.0 == row {
                    areas[index].columns.1 += 1;
                }
                continue;
            }
            if areas[index].columns.1 != column {
                return None;
            }
        }
        match areas.iter().position(|a| a.name == name) {
            Some(index) => {
                if areas[index].columns.0 != column || areas[index].rows.1 != row {
                    return None;
                }
                areas[index].rows.1 += 1;
                current = Some(index);
            }
            None => {
                areas.push(Area {
                    name: name.to_owned(),
                    columns: (column, column + 1),
                    rows: (row, row + 1),
                });
                current = Some(areas.len() - 1);
            }
        }
    }
    if column == 0 {
        return None;
    }
    if let Some(index) = current
        && areas[index].columns.1 != column + 1
    {
        return None;
    }
    Some((simplified.join(" "), column))
}

/// `grid-template-areas`: `none` or rectangular named areas in one or more strings,
/// serialized with each string's whitespace and runs of `.` simplified.
pub fn grid_template_areas(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    if parser
        .try_parse(|p| p.expect_ident_matching("none"))
        .is_ok()
    {
        return Specified::Parsed(parser.is_exhausted().then(|| "none".into()));
    }
    let (mut areas, mut strings, mut width) = (Vec::new(), Vec::new(), 0);
    while let Ok(string) = parser.try_parse(|p| p.expect_string().cloned()) {
        let row = strings.len() as u32 + 1;
        let Some((simplified, columns)) = area_row(&string, row, &mut areas) else {
            return Specified::Parsed(None);
        };
        if row == 1 {
            width = columns;
        } else if width != columns {
            return Specified::Parsed(None);
        }
        let mut out = String::new();
        if cssparser::serialize_string(&simplified, &mut out).is_err() {
            return Specified::Parsed(None);
        }
        strings.push(out);
    }
    let ok = !strings.is_empty() && parser.is_exhausted();
    Specified::Parsed(ok.then(|| strings.join(" ")))
}
