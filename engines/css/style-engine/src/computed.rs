//! Serialization of actual native computed scalars, shared by runtime and cached reads.
use crate::*;
use wega_css_parser::css_string;
use wega_css_values::*;
pub fn color(value: Color) -> String {
    if value.a == 255 {
        format!("rgb({}, {}, {})", value.r, value.g, value.b)
    } else {
        format!(
            "rgba({}, {}, {}, {})",
            value.r,
            value.g,
            value.b,
            value.a as f64 / 255.0
        )
    }
}
pub fn length(value: Length) -> String {
    match value {
        Length::Auto => "auto".into(),
        Length::Px(v) => format!("{v}px"),
        Length::Percent(v) => format!("{v}%"),
        Length::Em(v) => format!("{v}em"),
        Length::Rem(v) => format!("{v}rem"),
        Length::Vw(v) => format!("{v}vw"),
        Length::Vh(v) => format!("{v}vh"),
        Length::Calc([px, percent, em, rem]) => {
            format!("calc({px}px + {percent}% + {em}em + {rem}rem)")
        }
        Length::Clamp(terms) => {
            let [lo, value, hi] = terms.map(|[px, percent, em, rem]| {
                format!("calc({px}px + {percent}% + {em}em + {rem}rem)")
            });
            format!("clamp({lo}, {value}, {hi})")
        }
    }
}
/// The items joined by `separator`, or `none`.
fn list<T>(items: &[T], separator: &str, item: impl Fn(&T) -> String) -> String {
    if items.is_empty() {
        return "none".into();
    }
    items.iter().map(item).collect::<Vec<_>>().join(separator)
}
fn filter(function: &FilterFunction, current: Color) -> String {
    use FilterFunction as F;
    match function {
        F::Blur(v) => format!("blur({v}px)"),
        F::Brightness(v) => format!("brightness({v})"),
        F::Contrast(v) => format!("contrast({v})"),
        F::Grayscale(v) => format!("grayscale({v})"),
        F::HueRotate(v) => format!("hue-rotate({}deg)", v.to_degrees()),
        F::Invert(v) => format!("invert({v})"),
        F::Opacity(v) => format!("opacity({v})"),
        F::Saturate(v) => format!("saturate({v})"),
        F::Sepia(v) => format!("sepia({v})"),
        F::DropShadow {
            offset_x,
            offset_y,
            blur,
            color: shadow,
        } => format!(
            "drop-shadow({} {offset_x}px {offset_y}px {blur}px)",
            color(shadow.unwrap_or(current))
        ),
    }
}
pub fn scalar(style: &ComputedStyle, property: &str) -> Option<String> {
    Some(match property {
        "content" => match &style.content {
            Content::Normal => "normal".into(),
            Content::None => "none".into(),
            Content::Items(items) => items
                .iter()
                .map(|item| match item {
                    ContentItem::Text(text) => css_string(text),
                    ContentItem::OpenQuote => "open-quote".into(),
                    ContentItem::CloseQuote => "close-quote".into(),
                    ContentItem::NoOpenQuote => "no-open-quote".into(),
                    ContentItem::NoCloseQuote => "no-close-quote".into(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        },
        "quotes" => match &style.quotes {
            Quotes::Auto => "auto".into(),
            Quotes::None => "none".into(),
            Quotes::Pairs(pairs) => pairs
                .iter()
                .map(|(open, close)| format!("{} {}", css_string(open), css_string(close)))
                .collect::<Vec<_>>()
                .join(" "),
        },
        "display" => match style.display {
            Display::InlineBlock => "inline-block".into(),
            Display::TableRow => "table-row".into(),
            Display::TableCell => "table-cell".into(),
            Display::InlineFlex => "inline-flex".into(),
            Display::InlineGrid => "inline-grid".into(),
            Display::InlineTable => "inline-table".into(),
            Display::ListItem => "list-item".into(),
            Display::FlowRoot => "flow-root".into(),
            Display::TableRowGroup => "table-row-group".into(),
            Display::TableHeaderGroup => "table-header-group".into(),
            Display::TableFooterGroup => "table-footer-group".into(),
            Display::TableCaption => "table-caption".into(),
            Display::TableColumn => "table-column".into(),
            Display::TableColumnGroup => "table-column-group".into(),
            value => format!("{value:?}").to_ascii_lowercase(),
        },
        "position" => format!("{:?}", style.position).to_ascii_lowercase(),
        "box-sizing" => if style.box_sizing == BoxSizing::BorderBox {
            "border-box"
        } else {
            "content-box"
        }
        .into(),
        "aspect-ratio" => style
            .aspect_ratio
            .map_or_else(|| "auto".into(), |r| r.to_string()),
        "color" => color(style.color),
        "background-color" => color(style.background_color),
        "-webkit-text-fill-color" => color(style.text_paint_color()),
        "box-shadow" => list(&style.box_shadow, ", ", |l| {
            format!(
                "{} {}px {}px {}px {}px{}",
                color(l.color.unwrap_or(style.color)),
                l.offset_x,
                l.offset_y,
                l.blur_radius,
                l.spread,
                if l.inset { " inset" } else { "" }
            )
        }),
        "filter" => list(&style.filter, " ", |f| filter(f, style.color)),
        "width" => length(style.width),
        "height" => length(style.height),
        "min-width" => length(style.min_width),
        "min-height" => length(style.min_height),
        "max-width" => {
            if style.max_width == Length::Auto {
                "none".into()
            } else {
                length(style.max_width)
            }
        }
        "max-height" => {
            if style.max_height == Length::Auto {
                "none".into()
            } else {
                length(style.max_height)
            }
        }
        "margin-top" => length(style.margin.top),
        "margin-right" => length(style.margin.right),
        "margin-bottom" => length(style.margin.bottom),
        "margin-left" => length(style.margin.left),
        "padding-top" => length(style.padding.top),
        "padding-right" => length(style.padding.right),
        "padding-bottom" => length(style.padding.bottom),
        "padding-left" => length(style.padding.left),
        "font-size" => format!("{}px", style.font_size),
        "font-weight" => style.font_weight.to_string(),
        "cursor" => style.cursor.clone(),
        "font-family" => style.font_family.clone(),
        "font-style" => if style.font_italic {
            "italic"
        } else {
            "normal"
        }
        .into(),
        "line-height" => format!("{}px", style.line_height),
        "opacity" => style.opacity.to_string(),
        "white-space" => match style.white_space {
            WhiteSpace::Normal => "normal",
            WhiteSpace::NoWrap => "nowrap",
            WhiteSpace::Pre => "pre",
            WhiteSpace::PreWrap => "pre-wrap",
            WhiteSpace::PreLine => "pre-line",
            WhiteSpace::BreakSpaces => "break-spaces",
        }
        .into(),
        "visibility" => if style.visible { "visible" } else { "hidden" }.into(),
        "pointer-events" => if style.pointer_events { "auto" } else { "none" }.into(),
        "overflow-x" => format!("{:?}", style.overflow_x).to_ascii_lowercase(),
        "overflow-y" => format!("{:?}", style.overflow_y).to_ascii_lowercase(),
        "top" => length(style.top),
        "right" => length(style.right),
        "bottom" => length(style.bottom),
        "left" => length(style.left),
        "z-index" => style
            .z_index
            .map_or_else(|| "auto".into(), |v| v.to_string()),
        "flex-grow" => style.flex_grow.to_string(),
        "flex-shrink" => style.flex_shrink.to_string(),
        "flex-basis" => length(style.flex_basis),
        "row-gap" => format!("{}px", style.row_gap),
        "column-gap" => format!("{}px", style.column_gap),
        name if name.starts_with("--") => style.custom_properties.get(name)?.clone(),
        _ => return None,
    })
}
