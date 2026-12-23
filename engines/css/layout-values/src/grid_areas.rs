//! `grid-template-areas`, ported from Stylo `values/specified/position.rs`
//! (`TemplateAreas`, `TemplateAreasParser`, MPL-2.0).
use cssparser::Parser;
use wega_css_syntax::Specified;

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

/// The rows of a `grid-template-areas` value as they are parsed (Stylo
/// `TemplateAreasParser`).
#[derive(Default)]
pub struct AreaRows {
    areas: Vec<Area>,
    strings: Vec<String>,
    width: u32,
}

impl AreaRows {
    /// Add one row string; `false` if it is invalid, or not rectangular with the others.
    pub fn push(&mut self, string: &str) -> bool {
        let row = self.strings.len() as u32 + 1;
        let Some((simplified, columns)) = area_row(string, row, &mut self.areas) else {
            return false;
        };
        if row == 1 {
            self.width = columns;
        } else if self.width != columns {
            return false;
        }
        let mut out = String::new();
        if cssparser::serialize_string(&simplified, &mut out).is_err() {
            return false;
        }
        self.strings.push(out);
        true
    }

    /// The serialized row strings.
    pub fn strings(&self) -> &[String] {
        &self.strings
    }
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
    let mut rows = AreaRows::default();
    while let Ok(string) = parser.try_parse(|p| p.expect_string().cloned()) {
        if !rows.push(&string) {
            return Specified::Parsed(None);
        }
    }
    let ok = !rows.strings.is_empty() && parser.is_exhausted();
    Specified::Parsed(ok.then(|| rows.strings.join(" ")))
}
