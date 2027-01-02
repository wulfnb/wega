//! The open list of a `<select>`. It is a small document of its own, drawn over the page and
//! never visible to script, so text, scrolling and hit testing work as they do in pages.
use crate::document::{DocumentSetup, WegaDocument};
use crate::native_engine::NativeDocument;
use std::{cell::RefCell, rc::Rc, sync::Arc};
use wega_dom::layout::{Point, Rect, ViewportConfig};
use wega_dom::{DocumentView, Mutator as _, NodeKey, NodeView};

/// Rows that are visible before the list scrolls.
const ROWS: usize = 20;

pub(crate) struct SelectPopup {
    pub select: NodeKey,
    /// The options of the page, and their rows in this document.
    options: Vec<NodeKey>,
    rows: Vec<NodeKey>,
    /// Every row, with the group titles between them.
    lines: usize,
    line_height: f64,
    indented: bool,
    current: Option<usize>,
    native: NativeDocument,
    /// In CSS pixels of the page's viewport.
    rect: Rect,
}

pub(crate) enum Answer {
    Stay,
    Close,
    Choose(NodeKey),
}

impl SelectPopup {
    /// `None` if the select has no options to show.
    pub fn open(
        page: &WegaDocument,
        select: NodeKey,
        font_size: f64,
        fonts: Option<Arc<Vec<Vec<u8>>>>,
    ) -> Option<Self> {
        let options = page.options_of(select);
        if options.is_empty() {
            return None;
        }
        let line_height = (font_size * 1.5).round().max(16.0);
        let mut body = String::new();
        let (mut group, mut lines, mut indented) = (None, 0, false);
        for option in &options {
            let parent = page.node(*option).and_then(NodeView::parent);
            let parent = parent.filter(|key| *key != select);
            if parent != group {
                group = parent;
                if let Some(title) = group.and_then(|key| page.node(key)) {
                    let title = crate::view::escape(title.attr("label").unwrap_or_default());
                    body.push_str(&format!("<h6>{title}</h6>"));
                    lines += 1;
                }
            }
            indented |= group.is_some();
            let class = match (page.option_disabled(*option), group.is_some()) {
                (true, true) => "off in",
                (true, false) => "off",
                (false, true) => "in",
                (false, false) => "",
            };
            let label = crate::view::escape(&page.option_label(*option));
            body.push_str(&format!("<p class='{class}'>{label}</p>"));
            lines += 1;
        }
        let html = format!(
            "<!doctype html><style>*{{margin:0;padding:0;box-sizing:border-box}}\
             html{{background:#fff;color:#111;font:{font_size}px/{line_height}px sans-serif}}\
             p,h6{{height:{line_height}px;padding:0 6px;white-space:nowrap;overflow:hidden;font-size:inherit}}\
             .in{{padding-left:20px}}.off{{color:#888}}.at{{background:#1a5fb4;color:#fff}}</style>{body}"
        );
        let document = WegaDocument::from_html(
            &html,
            DocumentSetup {
                fonts: fonts.clone(),
                ..Default::default()
            },
        );
        let rows = document.query_selector_all("p").ok()?;
        let current = options.iter().position(|key| page.option_selected(*key));
        let native = NativeDocument::with_font_source(Rc::new(RefCell::new(document)), fonts);
        let mut popup = Self {
            select,
            indented,
            options,
            rows,
            lines,
            line_height,
            current: None,
            native,
            rect: Rect::default(),
        };
        popup.highlight(current);
        Some(popup)
    }
    /// The list belongs to a page that may have changed since it was opened.
    pub fn is_current(&self, page: &WegaDocument) -> bool {
        let usable = page
            .node(self.select)
            .is_some_and(|n| n.attr("disabled").is_none());
        usable && page.options_of(self.select) == self.options
    }
    /// Below the select, or above it where there is more room.
    pub fn place(&mut self, select: Rect, viewport: &ViewportConfig) {
        let scale = f64::from(viewport.scale * viewport.zoom);
        let (width, height) = (
            f64::from(viewport.width_px) / scale,
            f64::from(viewport.height_px) / scale,
        );
        let (below, above) = (height - select.y - select.height, select.y);
        let wanted = self.lines.min(ROWS) as f64 * self.line_height;
        let up = wanted > below && above > below;
        let room = if up { above } else { below }.max(self.line_height);
        let extra = if self.indented { 20.0 } else { 0.0 };
        let rect = Rect {
            width: (select.width + extra).clamp(40.0, width.max(40.0)),
            height: wanted.min(room),
            x: select.x,
            y: select.y,
        };
        self.rect = Rect {
            x: rect.x.min(width - rect.width).max(0.0),
            y: if up {
                select.y - rect.height
            } else {
                select.y + select.height
            },
            ..rect
        };
        let first = self.native.viewport.width_px != (self.rect.width * scale).round() as u32;
        self.native.viewport = ViewportConfig {
            width_px: (self.rect.width * scale).round().max(1.0) as u32,
            height_px: (self.rect.height * scale).round().max(1.0) as u32,
            dark: false,
            ..*viewport
        };
        if first {
            self.reveal();
        }
    }
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn record(&mut self) -> anyrender::Scene {
        let viewport = self.native.viewport;
        self.native.record_scene(&viewport)
    }
    fn highlight(&mut self, row: Option<usize>) {
        if row == self.current {
            return;
        }
        {
            let mut document = self.native.doc.borrow_mut();
            for (row, on) in [(self.current, false), (row, true)] {
                let Some(key) = row.and_then(|row| self.rows.get(row)).copied() else {
                    continue;
                };
                let class = document.node(key).and_then(|n| n.attr("class"));
                let class = class.unwrap_or_default().replace(" at", "");
                let class = if on { class + " at" } else { class };
                let name = html5ever::QualName::new(None, html5ever::ns!(), "class".into());
                let _ = wega_dom::mutate(&mut *document).set_attribute(key, name, &class);
            }
        }
        self.current = row;
    }
    /// Scrolls the highlighted row into view.
    fn reveal(&mut self) {
        self.native.ensure_layout();
        let Some(row) = self.current.and_then(|row| self.rows.get(row)) else {
            return;
        };
        if let Ok(row) = self.native.bounding_rect(*row) {
            let down = row.y + row.height - self.rect.height;
            let by = if row.y < 0.0 { row.y } else { down.max(0.0) };
            self.native.scroll_viewport_by(0.0, by);
        }
    }
    fn row_at(&mut self, x: f64, y: f64) -> Option<usize> {
        self.native.ensure_layout();
        let point = Point {
            x: x - self.rect.x,
            y: y - self.rect.y,
        };
        let key = self.native.element_at(point)?;
        self.rows.iter().position(|row| *row == key)
    }
    fn enabled(&self, page: &WegaDocument, row: usize) -> bool {
        self.options
            .get(row)
            .is_some_and(|key| !page.option_disabled(*key))
    }
    fn choose(&self, page: &WegaDocument, row: Option<usize>) -> Answer {
        match row.filter(|row| self.enabled(page, *row)) {
            Some(row) => Answer::Choose(self.options[row]),
            None => Answer::Stay,
        }
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        let r = self.rect;
        x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
    }
    pub fn hover(&mut self, page: &WegaDocument, x: f64, y: f64) {
        let row = self.row_at(x, y).filter(|row| self.enabled(page, *row));
        if row.is_some() {
            self.highlight(row);
        }
    }
    pub fn release(&mut self, page: &WegaDocument, x: f64, y: f64) -> Answer {
        let row = self.row_at(x, y);
        self.choose(page, row)
    }
    pub fn wheel(&mut self, dy: f64) {
        self.native.scroll_viewport_by(0.0, dy);
    }
    pub fn key(&mut self, page: &WegaDocument, key: &str) -> Answer {
        let enabled: Vec<_> = (0..self.options.len())
            .filter(|row| self.enabled(page, *row))
            .collect();
        let (Some(first), Some(last)) = (enabled.first().copied(), enabled.last().copied()) else {
            return if key == "Escape" {
                Answer::Close
            } else {
                Answer::Stay
            };
        };
        let at = self.current;
        let to = |by: isize| {
            let place = enabled.iter().position(|row| Some(*row) >= at).unwrap_or(0);
            let place = place.saturating_add_signed(by).min(enabled.len() - 1);
            at.map_or(first, |_| enabled[place])
        };
        let row = match key {
            "Escape" => return Answer::Close,
            "Enter" | " " | "Space" | "Tab" => return self.choose(page, at),
            "ArrowDown" => to(1),
            "ArrowUp" => to(-1),
            "PageDown" => to(ROWS as isize),
            "PageUp" => to(-(ROWS as isize)),
            "Home" => first,
            "End" => last,
            letter if letter.chars().count() == 1 => {
                let letter = letter.to_lowercase();
                let after = at.map_or(0, |at| at + 1);
                let starts = |row: &&usize| {
                    let label = page.option_label(self.options[**row]);
                    label.to_lowercase().starts_with(&letter)
                };
                let next = enabled.iter().filter(|row| **row >= after).find(starts);
                let Some(row) = next.or_else(|| enabled.iter().find(starts)) else {
                    return Answer::Stay;
                };
                *row
            }
            _ => return Answer::Stay,
        };
        self.highlight(Some(row));
        self.reveal();
        Answer::Stay
    }
}
