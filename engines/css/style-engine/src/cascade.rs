//! Cascade: matching, origin and specificity order, inheritance and `var()` resolution.
use crate::*;
use std::{borrow::Cow, collections::BTreeMap};
use wega_css_parser::*;
use wega_css_selectors::ComplexSelector;
use wega_css_values::*;
use wega_dom::{DocumentView, NodeKey, NodeKind, NodeView};

pub fn resolve_computed_style<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    parent_style: Option<&ComputedStyle>,
    author_sheets: &[&StyleSheet],
    media_ctx: Option<&MediaContext>,
) -> ComputedStyle {
    let context = StyleContext {
        sheets: author_sheets,
        media: media_ctx,
        ancestors: None,
    };
    resolve_element_style(doc, node_key, parent_style, &context)
}

/// What the styles of all elements in a flush depend on, and what is known of the ancestors
/// of one element.
#[derive(Clone, Copy)]
pub struct StyleContext<'a> {
    pub sheets: &'a [&'a StyleSheet],
    pub media: Option<&'a MediaContext>,
    /// The ancestors of the element, to skip rules that need others.
    pub ancestors: Option<&'a AncestorFilter>,
}

/// [`resolve_computed_style`] in a known context.
pub fn resolve_element_style<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    parent_style: Option<&ComputedStyle>,
    context: &StyleContext<'_>,
) -> ComputedStyle {
    cascade(doc, node_key, parent_style, context, None)
}

/// `ancestors` with `node` added: the filter for its children.
pub fn filter_for_children<'n>(
    ancestors: AncestorFilter,
    node: &impl NodeView<'n>,
) -> AncestorFilter {
    let Some(name) = node.element_name() else {
        return ancestors;
    };
    let class = node.attr("class").unwrap_or_default();
    ancestors.with_element(node.attr("id"), class.split_whitespace(), name.local)
}

/// Rules of `sheet` that may match an element, or its `pseudo` element, from its selector map, in source order.
pub(crate) fn candidate_rules<'a, 'n>(
    node: &impl NodeView<'n>,
    sheet: &'a StyleSheet,
    ancestors: Option<&AncestorFilter>,
    pseudo: Option<&str>,
) -> Vec<&'a Rule> {
    if !sheet.index.covers(sheet.rules.len()) {
        return sheet.rules.iter().collect();
    }
    let element = node.element_name().map(|n| n.local).unwrap_or_default();
    let class = node.attr("class").unwrap_or_default();
    sheet
        .index
        .candidates(
            node.attr("id"),
            class.split_whitespace(),
            element,
            ancestors,
            pseudo,
        )
        .into_iter()
        .map(|i| &sheet.rules[i])
        .collect()
}

/// The cascade for an element, or for its `pseudo` element with the element's own style as
/// `parent_style`. Presentational hints, the `style` attribute and size attributes apply
/// to elements only.
pub(crate) fn cascade<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    parent_style: Option<&ComputedStyle>,
    context: &StyleContext<'_>,
    pseudo: Option<&str>,
) -> ComputedStyle {
    let author_sheets = context.sheets;
    let default_ctx = MediaContext::default();
    let m_ctx = context.media.unwrap_or(&default_ctx);
    set_viewport(m_ctx.viewport_width, m_ctx.viewport_height);
    let mut style = parent_style.map_or_else(ComputedStyle::default, |p| ComputedStyle {
        // Inherited properties:
        custom_properties: p.custom_properties.clone(),
        line_height_factor: p.line_height_factor,
        letter_spacing: p.letter_spacing,
        font_size_adjust: p.font_size_adjust.clone(),
        text_balance: p.text_balance,
        word_spacing: p.word_spacing,
        line_height_normal: p.line_height_normal,
        color: p.color,
        text_fill_color: p.text_fill_color,
        border_spacing: p.border_spacing,
        border_collapse: p.border_collapse,
        caption_bottom: p.caption_bottom,
        empty_cells_hide: p.empty_cells_hide,
        visibility_collapse: p.visibility_collapse,
        visible: p.visible,
        pointer_events: p.pointer_events,
        cursor: p.cursor.clone(),
        quotes: p.quotes.clone(),
        font_size: p.font_size,
        root_font_size: p.root_font_size,
        line_height: p.line_height,
        text_align: p.text_align,
        font_family: p.font_family.clone(),
        font_weight: p.font_weight,
        font_italic: p.font_italic,
        white_space: p.white_space,
        writing_mode: p.writing_mode,
        direction_rtl: p.direction_rtl,
        ..Default::default()
    });

    let Some(node) = doc.node(node_key) else {
        return style;
    };
    if node.kind() != NodeKind::Element {
        return style;
    };

    let is_document_element = pseudo.is_none()
        && node
            .parent()
            .and_then(|p| doc.node(p))
            .is_some_and(|n| n.kind() == NodeKind::Document);
    // Registered custom properties (`@property`) start at their initial value:
    // on every element when they do not inherit, otherwise from the root.
    let mut variables = Variables {
        inherited: std::mem::take(&mut style.custom_properties),
        changes: BTreeMap::new(),
    };
    for sheet in author_sheets {
        for (name, initial, inherits) in &sheet.registered_properties {
            if !inherits || variables.get(name).is_none() {
                variables.set(name, Some(initial));
            }
        }
    }
    let mut matched: Vec<MatchedDecl<'_>> = Vec::new();

    // 1. UA Stylesheet
    let mut order = 0;
    let matches = |selector: &ComplexSelector| match pseudo {
        Some(name) => selector.matches_pseudo_element(doc, node_key, name),
        None => selector.matches(doc, node_key),
    };
    let mut rule_id = 0;
    for rule in candidate_rules(&node, user_agent(), context.ancestors, pseudo) {
        if !rule.media.iter().all(|group| matches_media(group, m_ctx)) {
            continue;
        }
        for sel in &rule.selectors {
            if matches(sel) {
                let spec = sel.specificity();
                rule_id += 1;
                for d in &rule.declarations {
                    matched.push(MatchedDecl {
                        rule: rule_id,
                        layer: u32::MAX,
                        declaration: Cow::Borrowed(d),
                        origin: 0,
                        specificity: spec,
                        source_order: order,
                    });
                    order += 1;
                }
            }
        }
    }

    // HTML presentational attributes map to author-level hints with zero
    // specificity that precede every authored rule (HTML §15 Rendering).
    let hints = if pseudo.is_none() {
        presentational_hints(doc, node_key)
    } else {
        Vec::new()
    };
    for (property, value) in hints {
        rule_id += 1;
        matched.push(MatchedDecl {
            rule: rule_id,
            layer: u32::MAX,
            declaration: Cow::Owned(Declaration {
                typed: PropertyDeclaration::parse(property, &value),
                property: property.into(),
                value,
                important: false,
            }),
            origin: 1,
            specificity: (0, 0, 0),
            source_order: 0,
        });
    }
    // 2. Author Stylesheets
    for (sheet_index, sheet) in author_sheets.iter().enumerate() {
        for rule in candidate_rules(&node, sheet, context.ancestors, pseudo) {
            let layer = rule.layer.map_or(u32::MAX, |l| {
                (sheet_index as u32)
                    .saturating_mul(4096)
                    .saturating_add(l.min(4095))
            });
            if !rule.media.iter().all(|group| matches_media(group, m_ctx)) {
                continue;
            }
            for sel in &rule.selectors {
                if matches(sel) {
                    let spec = sel.specificity();
                    rule_id += 1;
                    for d in &rule.declarations {
                        matched.push(MatchedDecl {
                            rule: rule_id,
                            layer,
                            declaration: Cow::Borrowed(d),
                            origin: 1,
                            specificity: spec,
                            source_order: order,
                        });
                        order += 1;
                    }
                }
            }
        }
    }

    // 3. Inline style attribute
    if let Some(inline_css) = node.attr("style").filter(|_| pseudo.is_none()) {
        rule_id += 1;
        for d in parse_declarations(inline_css) {
            matched.push(MatchedDecl {
                rule: rule_id,
                layer: u32::MAX,
                declaration: Cow::Owned(d),
                origin: 2,
                specificity: (1, 0, 0), // Inline origin weight
                source_order: order,
            });
            order += 1;
        }
    }

    // Sort according to CSS Cascade:
    // 1. Important (true > false)
    // 2. Origin (Inline > Author > UA for normal; UA > Author > Inline for !important)
    // 3. Specificity
    // 4. Source order
    matched.sort_by(|a, b| {
        if a.important != b.important {
            return a.important.cmp(&b.important);
        }
        let (origin_a, origin_b) = if a.important {
            (
                if a.origin == 0 { 3 } else { a.origin },
                if b.origin == 0 { 3 } else { b.origin },
            )
        } else {
            (a.origin, b.origin)
        };
        if origin_a != origin_b {
            return origin_a.cmp(&origin_b);
        }
        // Cascade layers: later layers and then unlayered rules win for
        // normal declarations; the order reverses for !important ones.
        if a.layer != b.layer {
            return if a.important {
                b.layer.cmp(&a.layer)
            } else {
                a.layer.cmp(&b.layer)
            };
        }
        if a.specificity != b.specificity {
            return a.specificity.cmp(&b.specificity);
        }
        a.source_order.cmp(&b.source_order)
    });

    // Resolve custom properties before ordinary properties, independent of order.
    for decl in &matched {
        if decl.property.starts_with("--") {
            match decl.value.trim() {
                "initial" => variables.set(&decl.property, None),
                "inherit" | "unset" => {
                    let parent = parent_style.and_then(|p| p.custom_properties.get(&decl.property));
                    variables.set(&decl.property, parent.map(String::as_str));
                }
                _ => variables.set(&decl.property, Some(&decl.value)),
            }
        }
    }
    style.custom_properties = variables.finish();
    // Pending variable shorthands participate in the cascade as their
    // longhands. Expand only after substitution, retaining the original rank.
    // Invalid-at-computed-value shorthands reset their longhands (CSS Variables
    // 3.1); an earlier declaration must not silently become the winner.
    let matched: Vec<MatchedDecl<'_>> = matched
        .into_iter()
        .flat_map(|d| {
            let names = shorthand_properties(&d.property);
            if names.is_empty() {
                return vec![d];
            }
            let value =
                substitute(&d.value, &style.custom_properties).unwrap_or_else(|| "unset".into());
            let mut expanded =
                expand_shorthand(Declaration::new(d.property.clone(), value, d.important));
            if expanded.is_empty() {
                expanded = names
                    .iter()
                    .map(|p| Declaration::new(*p, "unset", d.important))
                    .collect();
            }
            expanded
                .into_iter()
                .map(|e| MatchedDecl {
                    layer: u32::MAX,
                    declaration: Cow::Owned(e),
                    ..d.clone()
                })
                .collect()
        })
        .collect();
    let mut matched = apply_reverts(matched);
    // Font-relative computed values and currentColor use the winning font and
    // color, regardless of declaration order or selector specificity.
    matched.sort_by_key(|d| match d.property.as_str() {
        "writing-mode" | "direction" => 0,
        "font-size" => 0,
        "color" | "line-height" => 1,
        _ => 2,
    });
    // `border-width` starts as `medium` and `border-color` as the element's own color; the
    // width of a side without a style is dropped at the end.
    let mut borders_ready = false;
    for decl in matched {
        if decl.property.starts_with("--") {
            continue;
        }
        if !borders_ready
            && !matches!(
                decl.property.as_str(),
                "writing-mode" | "direction" | "font-size" | "color" | "line-height"
            )
        {
            borders_ready = true;
            let side = BorderSide {
                width: 3.0,
                color: style.color,
            };
            style.borders = Borders {
                top: side,
                right: side,
                bottom: side,
                left: side,
            };
        }
        match &decl.typed {
            Parsed::Typed(typed) => {
                if matches!(decl.property.as_str(), "background-color" | "background") {
                    style.background_color_current = None;
                }
                apply_typed(&mut style, typed.clone());
                continue;
            }
            Parsed::Invalid => continue,
            Parsed::Deferred => {}
        }
        let attribute = |name: &str| node.attr(name).map(str::to_owned);
        let value = substitute_attr(&decl.value, &attribute)
            .and_then(|value| substitute(&value, &style.custom_properties));
        // `lh` in `line-height` itself refers to the parent, whose value is still in place.
        let line_height = style
            .line_height_factor
            .filter(|_| decl.property != "line-height")
            .map_or(style.line_height, |factor| factor * style.font_size);
        let value = value.map(|v| resolve_line_height_units(&v, line_height).unwrap_or(v));
        let inherited = matches!(
            decl.property.as_str(),
            "color"
                | "-webkit-text-fill-color"
                | "visibility"
                | "border-collapse"
                | "border-spacing"
                | "caption-side"
                | "empty-cells"
                | "pointer-events"
                | "cursor"
                | "quotes"
                | "font-size"
                | "font-family"
                | "font-weight"
                | "font-style"
                | "line-height"
                | "letter-spacing"
                | "font-size-adjust"
                | "text-wrap"
                | "text-wrap-mode"
                | "text-wrap-style"
                | "word-spacing"
                | "text-align"
                | "white-space"
                | "writing-mode"
                | "direction"
        );
        let value = value
            .as_deref()
            .unwrap_or(if inherited { "inherit" } else { "initial" });
        if value == "inherit" || (value == "unset" && inherited) {
            copy_property(
                &mut style,
                parent_style.unwrap_or(&ComputedStyle::default()),
                &decl.property,
            );
        } else if value == "initial" || value == "unset" {
            copy_property(&mut style, &ComputedStyle::default(), &decl.property);
        } else if decl.property == "font-size" {
            if let Some(l) =
                Length::parse(value).filter(|l| !matches!(l, Length::Vw(_) | Length::Vh(_)))
            {
                let parent_size = parent_style.map(|p| p.font_size).unwrap_or(16.0);
                let size = l.resolve(
                    parent_size,
                    parent_size,
                    if is_document_element {
                        16.0
                    } else {
                        style.root_font_size
                    },
                );
                if size >= 0.0 && size.is_finite() {
                    style.font_size = size;
                    if is_document_element {
                        style.root_font_size = size;
                    }
                }
            }
        } else if decl.property == "color" && value.eq_ignore_ascii_case("currentcolor") {
            style.color = parent_style.map(|p| p.color).unwrap_or(Color::BLACK);
        } else {
            // Strings may contain the word `currentcolor`.
            let resolved = if matches!(decl.property.as_str(), "content" | "quotes") {
                value.to_owned()
            } else {
                resolve_current_color(value, style.color)
            };
            apply_declaration(&mut style, &decl.property, &resolved);
            if matches!(decl.property.as_str(), "background-color" | "background") {
                style.background_color_current = (resolved != value).then(|| value.to_owned());
            }
        }
    }
    for (side, line) in [
        &mut style.borders.top,
        &mut style.borders.right,
        &mut style.borders.bottom,
        &mut style.borders.left,
    ]
    .into_iter()
    .zip(style.border_styles)
    {
        if line.is_none() {
            side.width = 0.0;
        }
    }
    if let Some(factor) = style.line_height_factor {
        style.line_height = style.font_size * factor;
    }
    if style.font_size_adjust == Some(FontSizeAdjust::FromOwnFont) {
        let font = (
            style.font_family.clone(),
            style.font_weight,
            style.font_italic,
        );
        style.font_size_adjust = Some(FontSizeAdjust::FromFont(font.into()));
    }
    if let Some(mask) = style.mask_image.clone() {
        style.background_image = Some(mask);
        style.background_color = Color::TRANSPARENT;
        style.background_size = style.mask_size.clone().unwrap_or(BackgroundSize::Auto);
        style.background_position = style
            .mask_position
            .unwrap_or((Length::Percent(0.0), Length::Percent(0.0)));
        style.background_repeat = style.mask_repeat.unwrap_or((true, true));
    }
    if pseudo.is_some() {
        return style;
    }
    if let Some(el_name) = node.element_name() {
        let tag = el_name.local;
        if matches!(tag, "img" | "iframe" | "canvas" | "video" | "embed" | "svg") {
            if style.width == Length::Auto
                && let Some(w_attr) = node.attr("width")
                && let Some(l) =
                    Length::parse(w_attr).or_else(|| w_attr.parse::<f64>().ok().map(Length::Px))
            {
                style.width = l;
            }
            if style.height == Length::Auto
                && let Some(h_attr) = node.attr("height")
                && let Some(l) =
                    Length::parse(h_attr).or_else(|| h_attr.parse::<f64>().ok().map(Length::Px))
            {
                style.height = l;
            }
        }
    }
    if node.element_name().is_some_and(|n| n.local == "canvas") {
        if style.width == Length::Auto {
            style.width = Length::Px(300.0);
        }
        if style.height == Length::Auto {
            style.height = Length::Px(150.0);
        }
    }
    style
}

/// Replace each `currentcolor` keyword in `value` with `color`.
pub(crate) fn resolve_current_color(value: &str, color: Color) -> String {
    let lower = value.to_ascii_lowercase();
    if !lower.contains("currentcolor") {
        return value.to_owned();
    }
    let replacement = format!(
        "rgba({},{},{},{})",
        color.r,
        color.g,
        color.b,
        color.a as f32 / 255.0
    );
    let mut out = String::new();
    let mut rest = 0;
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(i) = lower[from..].find("currentcolor").map(|i| i + from) {
        let end = i + "currentcolor".len();
        let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
        let standalone =
            (i == 0 || !ident(bytes[i - 1])) && (end == bytes.len() || !ident(bytes[end]));
        if standalone {
            out.push_str(&value[rest..i]);
            out.push_str(&replacement);
            rest = end;
        }
        from = end;
    }
    out.push_str(&value[rest..]);
    out
}
