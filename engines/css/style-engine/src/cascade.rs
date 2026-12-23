//! Cascade: matching, origin and specificity order, inheritance and `var()` resolution.
use crate::*;
use wega_css_parser::*;
use wega_css_selectors::ComplexSelector;
use wega_css_values::*;
use wega_dom::{DocumentView, NodeKey, NodeKind, NodeView};

#[derive(Debug, Clone)]
pub(crate) struct MatchedDecl {
    property: String,
    value: String,
    typed: Parsed,
    origin: u8, // 0 = UA, 1 = Author, 2 = Inline
    important: bool,
    specificity: (usize, usize, usize),
    source_order: usize,
    /// Cascade layer rank for author rules; unlayered rules rank highest.
    layer: u32,
    /// The style rule (per matching selector) the declaration came from, for `revert-rule`.
    rule: usize,
}

pub fn resolve_computed_style<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    parent_style: Option<&ComputedStyle>,
    author_sheets: &[&StyleSheet],
    media_ctx: Option<&MediaContext>,
) -> ComputedStyle {
    cascade(doc, node_key, parent_style, author_sheets, media_ctx, None)
}

/// Rules of `sheet` that may match an element, from its selector map, in source order.
pub(crate) fn candidate_rules<'a, 'n>(
    node: &impl NodeView<'n>,
    sheet: &'a StyleSheet,
) -> Vec<&'a Rule> {
    if !sheet.index.covers(sheet.rules.len()) {
        return sheet.rules.iter().collect();
    }
    let element = node.element_name().map(|n| n.local).unwrap_or_default();
    let class = node.attr("class").unwrap_or_default();
    sheet
        .index
        .candidates(node.attr("id"), class.split_whitespace(), element)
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
    author_sheets: &[&StyleSheet],
    media_ctx: Option<&MediaContext>,
    pseudo: Option<&str>,
) -> ComputedStyle {
    let default_ctx = MediaContext::default();
    let m_ctx = media_ctx.unwrap_or(&default_ctx);
    set_viewport(m_ctx.viewport_width, m_ctx.viewport_height);
    let mut style = parent_style.map_or_else(ComputedStyle::default, |p| ComputedStyle {
        // Inherited properties:
        custom_properties: p.custom_properties.clone(),
        line_height_factor: p.line_height_factor,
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
    for sheet in author_sheets {
        for (name, initial, inherits) in &sheet.registered_properties {
            if !inherits || !style.custom_properties.contains_key(name) {
                style
                    .custom_properties
                    .insert(name.clone(), initial.clone());
            }
        }
    }
    let mut matched: Vec<MatchedDecl> = Vec::new();

    // 1. UA Stylesheet
    let mut order = 0;
    let matches = |selector: &ComplexSelector| match pseudo {
        Some(name) => selector.matches_pseudo_element(doc, node_key, name),
        None => selector.matches(doc, node_key),
    };
    let mut rule_id = 0;
    USER_AGENT.with(|ua| {
        for rule in candidate_rules(&node, ua) {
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
                            property: d.property.clone(),
                            value: d.value.clone(),
                            typed: d.typed.clone(),
                            origin: 0,
                            important: d.important,
                            specificity: spec,
                            source_order: order,
                        });
                        order += 1;
                    }
                }
            }
        }
    });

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
            typed: PropertyDeclaration::parse(property, &value),
            property: property.into(),
            value,
            origin: 1,
            important: false,
            specificity: (0, 0, 0),
            source_order: 0,
        });
    }
    // 2. Author Stylesheets
    for (sheet_index, sheet) in author_sheets.iter().enumerate() {
        for rule in candidate_rules(&node, sheet) {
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
                            property: d.property.clone(),
                            value: d.value.clone(),
                            typed: d.typed.clone(),
                            origin: 1,
                            important: d.important,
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
                property: d.property,
                value: d.value,
                typed: d.typed.clone(),
                origin: 2,
                important: d.important,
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
                "initial" => {
                    style.custom_properties.remove(&decl.property);
                }
                "inherit" | "unset" => {
                    if let Some(value) =
                        parent_style.and_then(|p| p.custom_properties.get(&decl.property))
                    {
                        style
                            .custom_properties
                            .insert(decl.property.clone(), value.clone());
                    } else {
                        style.custom_properties.remove(&decl.property);
                    }
                }
                _ => {
                    style
                        .custom_properties
                        .insert(decl.property.clone(), decl.value.clone());
                }
            }
        }
    }
    style.custom_properties = resolve_variables(&style.custom_properties);
    // Pending variable shorthands participate in the cascade as their
    // longhands. Expand only after substitution, retaining the original rank.
    // Invalid-at-computed-value shorthands reset their longhands (CSS Variables
    // 3.1); an earlier declaration must not silently become the winner.
    let matched: Vec<MatchedDecl> = matched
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
                    property: e.property,
                    value: e.value,
                    typed: e.typed,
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
        "color" => 1,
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
                "writing-mode" | "direction" | "font-size" | "color"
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
        match decl.typed {
            Parsed::Typed(typed) => {
                if matches!(decl.property.as_str(), "background-color" | "background") {
                    style.background_color_current = None;
                }
                apply_typed(&mut style, typed);
                continue;
            }
            Parsed::Invalid => continue,
            Parsed::Deferred => {}
        }
        let attribute = |name: &str| node.attr(name).map(str::to_owned);
        let value = substitute_attr(&decl.value, &attribute)
            .and_then(|value| substitute(&value, &style.custom_properties));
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

pub(crate) fn copy_property(target: &mut ComputedStyle, source: &ComputedStyle, prop: &str) {
    if prop == "flex-wrap" {
        target.flex_wrap = source.flex_wrap;
        target.flex_wrap_reverse = source.flex_wrap_reverse;
        target.flex_balance = source.flex_balance;
        return;
    }
    if matches!(prop, "background-color" | "background") {
        target.background_color_current = source.background_color_current.clone();
        // A currentcolor-relative value resolves against the inheriting element's color.
        if let Some(declared) = &source.background_color_current
            && let Some(color) = Color::parse(&resolve_current_color(declared, target.color))
        {
            target.background_color = color;
            return;
        }
    }
    macro_rules! copy { ($($name:literal => $field:ident),* $(,)?) => { match prop { $( $name => target.$field=source.$field.clone(), )* _=>{} } }; }
    copy! { "display"=>display,"position"=>position,"box-sizing"=>box_sizing,
    "color"=>color,"background-color"=>background_color,"background"=>background_color,
    "width"=>width,"height"=>height,"min-width"=>min_width,"max-width"=>max_width,"min-height"=>min_height,"max-height"=>max_height,
    "margin"=>margin,"padding"=>padding,"border"=>borders,"font-size"=>font_size,"font-family"=>font_family,
    "font-weight"=>font_weight,"font-style"=>font_italic,"white-space"=>white_space,"text-align"=>text_align,
    "opacity"=>opacity,"visibility"=>visible,"border-collapse"=>border_collapse,"border-spacing"=>border_spacing,"caption-side"=>caption_bottom,"empty-cells"=>empty_cells_hide,"table-layout"=>table_fixed,"pointer-events"=>pointer_events,"cursor"=>cursor,"content"=>content,"quotes"=>quotes,"top"=>top,"right"=>right,"bottom"=>bottom,"left"=>left,"z-index"=>z_index,
    "transform"=>transform,"box-shadow"=>box_shadow,"filter"=>filter,"background-clip"=>background_clip_text,
    "-webkit-text-fill-color"=>text_fill_color,"border-radius"=>border_radii,
    "overflow-x"=>overflow_x,"overflow-y"=>overflow_y,"flex-direction"=>flex_direction,
    "flex-grow"=>flex_grow,"flex-shrink"=>flex_shrink,"flex-basis"=>flex_basis,"align-items"=>align_items,"justify-content"=>justify_content,"align-content"=>align_content,"writing-mode"=>writing_mode,"direction"=>direction_rtl,"object-fit"=>object_fit,"object-position"=>object_position,"vertical-align"=>vertical_align }
    if prop == "line-height" {
        target.line_height = source.line_height;
        target.line_height_factor = source.line_height_factor;
    }
    if let Some(i) = [
        "border-top-left-radius",
        "border-top-right-radius",
        "border-bottom-right-radius",
        "border-bottom-left-radius",
    ]
    .iter()
    .position(|p| *p == prop)
    {
        target.border_radii[i] = source.border_radii[i];
    }
}

/// Resolve `revert`, `revert-layer` and `revert-rule` (CSS Cascade 5 §7.3–7.4).
///
/// Declarations are in cascade order and are applied in turn, each overriding the last. A
/// revert keyword for a property removes the earlier declarations for it in the scope it
/// rolls back: `revert` its origin (and the ones above it), `revert-layer` its layer in
/// its origin, `revert-rule` its own rule. What remains below is the reverted value; with
/// nothing below, the property keeps its inherited or initial value, as `unset` does.
fn apply_reverts(matched: Vec<MatchedDecl>) -> Vec<MatchedDecl> {
    let mut out: Vec<MatchedDecl> = Vec::with_capacity(matched.len());
    for decl in matched {
        let keyword = decl.value.trim().to_ascii_lowercase();
        let rolled_back: Box<dyn Fn(&MatchedDecl) -> bool> = match keyword.as_str() {
            // Author and inline declarations both roll back to the user-agent origin.
            "revert" => {
                let origin = decl.origin;
                Box::new(move |d| d.origin >= origin.min(1))
            }
            "revert-layer" => {
                let (origin, layer) = (decl.origin, decl.layer);
                Box::new(move |d| d.origin == origin && d.layer == layer)
            }
            "revert-rule" => {
                let rule = decl.rule;
                Box::new(move |d| d.rule == rule)
            }
            _ => {
                out.push(decl);
                continue;
            }
        };
        out.retain(|d| d.property != decl.property || !rolled_back(d));
    }
    out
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
