//! Build the box tree from the DOM and computed styles.
use crate::*;
use wega_dom::{DocumentView, NodeKey, NodeKind, NodeView};

pub fn build_box_tree<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    parent_style: Option<&ComputedStyle>,
    author_sheets: &[&StyleSheet],
    media_ctx: Option<&MediaContext>,
) -> Option<LayoutBox> {
    let mut cache = StyleCache::default();
    rebuild_box_tree(
        doc,
        node_key,
        parent_style,
        author_sheets,
        media_ctx,
        &mut cache,
        &|_| {},
    )
}

/// [`build_box_tree`] with the styles in `cache` that are not stale, which then holds those of
/// the new tree. `finish` prepares each new style for layout.
pub fn rebuild_box_tree<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    parent_style: Option<&ComputedStyle>,
    author_sheets: &[&StyleSheet],
    media_ctx: Option<&MediaContext>,
    cache: &mut StyleCache,
    finish: &dyn Fn(&mut SharedStyle),
) -> Option<LayoutBox> {
    let mut pending = vec![(node_key, 0usize)];
    let mut node_count = 0usize;
    let mut text_bytes = 0usize;
    while let Some((key, depth)) = pending.pop() {
        node_count += 1;
        if depth > MAX_NATIVE_LAYOUT_DEPTH || node_count > 30_000 || text_bytes > 4 * 1024 * 1024 {
            cache.clear();
            return None;
        }
        if let Some(n) = doc.node(key) {
            text_bytes = text_bytes.saturating_add(n.text().map(str::len).unwrap_or(0));
            if text_bytes > 4 * 1024 * 1024 {
                cache.clear();
                return None;
            }
            pending.extend(n.children().map(|k| (k, depth + 1)));
        }
    }
    // Styles flow down; completed boxes flow up. Keep traversal frames on the
    // heap so accepted-depth documents do not exhaust the engine thread stack.
    use std::rc::Rc;
    let context = StyleContext {
        sheets: author_sheets,
        media: media_ctx,
        ancestors: None,
    };
    let filter = Rc::new(ancestors_of(doc, node_key));
    let mut styles = Styles::new(cache, finish);
    let mut work = vec![(
        node_key,
        parent_style.cloned().map(SharedStyle::from),
        filter,
        false,
        false,
    )];
    let mut built = std::collections::HashMap::new();
    let mut generated = GeneratedContent::new(doc, context);
    // `new` is whether the parent, or on exit the node itself, was styled anew.
    while let Some((key, parent, filter, new, exit)) = work.pop() {
        let Some(node) = doc.node(key) else {
            continue;
        };
        if !exit {
            let (style, new) = match node.kind() {
                NodeKind::Element => styles.element(key, node.parent(), new, || {
                    let context = StyleContext {
                        ancestors: Some(&filter),
                        ..context
                    };
                    resolve_element_style(doc, key, parent.as_deref(), &context)
                }),
                NodeKind::Document => {
                    let style = ComputedStyle {
                        display: Display::Block,
                        ..Default::default()
                    };
                    (style.into(), styles.is_stale(key))
                }
                NodeKind::Text => (parent.unwrap_or_default(), new),
                _ => continue,
            };
            if style.display == Display::None {
                continue;
            }
            // Boxes are styled in document order: `::before` on entry, `::after` on exit.
            let before = styles.generated(key.before(), new, || {
                generated.style(key.before(), &style, &filter)
            });
            if let Some(before) = before {
                let boxes = generated.boxes(key.before(), before);
                built.insert(key.before(), boxes);
            }
            work.push((key, Some(style.clone()), filter.clone(), new, true));
            if !node.element_name().is_some_and(|n| n.local == "svg") {
                let filter = Rc::new(filter_for_children(*filter, &node));
                work.extend(
                    node.children()
                        .rev()
                        .map(|child| (child, Some(style.clone()), filter.clone(), new, false)),
                );
            }
        } else {
            let style = parent.unwrap();
            let after = styles
                .generated(key.after(), new, || {
                    generated.style(key.after(), &style, &filter)
                })
                .map(|after| generated.boxes(key.after(), after))
                .unwrap_or_default();
            let children: Vec<LayoutBox> = std::iter::once(key.before())
                .chain(node.children())
                .filter_map(|child| built.remove(&child))
                .flatten()
                .chain(after)
                .collect();
            if style.display == Display::Contents
                && node.kind() == NodeKind::Element
                && key != node_key
            {
                // `display: contents` boxes are replaced by their children.
                built.insert(key, children);
            } else if let Some(b) = build_box_node(doc, key, style, children) {
                built.insert(key, vec![*b]);
            }
        }
    }
    built
        .remove(&node_key)
        .and_then(|mut b| (b.len() == 1).then(|| b.remove(0)))
}

fn ancestors_of<D: DocumentView>(doc: &D, key: NodeKey) -> AncestorFilter {
    let parent = |key| doc.node(key).and_then(|n| n.parent());
    std::iter::successors(parent(key), |key| parent(*key))
        .filter_map(|key| doc.node(key))
        .fold(AncestorFilter::default(), |filter, node| {
            filter_for_children(filter, &node)
        })
}

/// The box an element with this `display` generates, if any.
pub(crate) fn display_box_type(display: Display) -> Option<BoxType> {
    Some(match display {
        Display::Block
        | Display::ListItem
        | Display::FlowRoot
        | Display::Contents
        | Display::TableCaption
        | Display::TableRowGroup
        | Display::TableHeaderGroup
        | Display::TableFooterGroup => BoxType::Block,
        Display::Inline => BoxType::Inline,
        Display::InlineBlock => BoxType::InlineBlock,
        Display::Flex | Display::InlineFlex => BoxType::Flex,
        Display::Grid | Display::InlineGrid => BoxType::Grid,
        Display::Table | Display::InlineTable => BoxType::Table,
        Display::TableRow => BoxType::TableRow,
        Display::TableCell => BoxType::TableCell,
        Display::TableColumn | Display::TableColumnGroup => BoxType::TableColumn,
        Display::None => return None,
    })
}

pub fn build_box_node<D: DocumentView>(
    doc: &D,
    node_key: NodeKey,
    style: SharedStyle,
    mut raw_children: Vec<LayoutBox>,
) -> Option<Box<LayoutBox>> {
    let node = doc.node(node_key)?;
    match node.kind() {
        NodeKind::Element => {
            if style.display == Display::None {
                return None;
            }

            let mut box_type = display_box_type(style.display)?;
            raw_children = fix_table_children(box_type, &style, raw_children);
            // Block-in-inline: an inline that contains block-level boxes is
            // split around them in CSS 2.1 §9.2.1.1. Approximate the split by
            // making the inline itself block-level, so its block children
            // stack instead of being shaped as inline content.
            if box_type == BoxType::Inline && raw_children.iter().any(LayoutBox::is_block_level) {
                box_type = BoxType::Block;
            }
            // Floats and positioned boxes are blockified (CSS 2.1 §9.7).
            let positioned = matches!(style.position, Position::Absolute | Position::Fixed);
            let floating = style.float != Float::None && !positioned;
            if floating && matches!(box_type, BoxType::Inline | BoxType::InlineBlock)
                || (floating || positioned) && is_table_part(style.display)
            {
                box_type = BoxType::Block;
            }

            let mut layout_box = Box::new(LayoutBox::new(Some(node_key), box_type, style.clone()));
            layout_box.inline_level = !floating
                && matches!(
                    style.display,
                    Display::InlineFlex | Display::InlineGrid | Display::InlineTable
                );
            layout_box.is_root = node.element_name().is_some_and(|n| n.local == "html")
                && node
                    .parent()
                    .and_then(|p| doc.node(p))
                    .is_some_and(|n| n.kind() == NodeKind::Document);
            layout_box.is_body = node.element_name().is_some_and(|n| n.local == "body")
                && node
                    .parent()
                    .and_then(|p| doc.node(p))
                    .and_then(|n| n.element_name().map(|e| e.local == "html"))
                    .unwrap_or(false);

            if node
                .element_name()
                .is_some_and(|n| n.local.eq_ignore_ascii_case("br"))
            {
                layout_box.text_content = Some("\n".into());
            }
            if let Some(el_name) = node.element_name() {
                let tag: &str = el_name.local;
                if tag.eq_ignore_ascii_case("input") {
                    let input_type = node.attr("type").unwrap_or("text").to_ascii_lowercase();
                    if input_type == "checkbox" {
                        layout_box.form_state = Some(FormState {
                            kind: Some(FormControlKind::Checkbox),
                            checked: node.attr("checked").is_some(),
                            disabled: node.attr("disabled").is_some(),
                            ..Default::default()
                        });
                    } else if input_type == "radio" {
                        layout_box.form_state = Some(FormState {
                            kind: Some(FormControlKind::Radio),
                            checked: node.attr("checked").is_some(),
                            disabled: node.attr("disabled").is_some(),
                            ..Default::default()
                        });
                    } else if matches!(input_type.as_str(), "submit" | "button" | "reset") {
                        layout_box.form_state = Some(FormState {
                            kind: Some(FormControlKind::Button),
                            disabled: node.attr("disabled").is_some(),
                            ..Default::default()
                        });
                    } else {
                        let is_password = input_type == "password";
                        layout_box.form_state = Some(FormState {
                            kind: Some(FormControlKind::TextInput {
                                is_password,
                                is_textarea: false,
                            }),
                            disabled: node.attr("disabled").is_some(),
                            ..Default::default()
                        });
                    }
                } else if tag.eq_ignore_ascii_case("textarea") {
                    layout_box.form_state = Some(FormState {
                        kind: Some(FormControlKind::TextInput {
                            is_password: false,
                            is_textarea: true,
                        }),
                        disabled: node.attr("disabled").is_some(),
                        ..Default::default()
                    });
                } else if tag.eq_ignore_ascii_case("select") {
                    layout_box.form_state = Some(FormState {
                        kind: Some(FormControlKind::Select),
                        disabled: node.attr("disabled").is_some(),
                        ..Default::default()
                    });
                } else if tag.eq_ignore_ascii_case("button") {
                    layout_box.form_state = Some(FormState {
                        kind: Some(FormControlKind::Button),
                        disabled: node.attr("disabled").is_some(),
                        ..Default::default()
                    });
                }
            }
            let columns = if box_type == BoxType::TableColumn {
                "span"
            } else {
                "colspan"
            };
            layout_box.table_col_span = node
                .attr(columns)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 256);
            layout_box.table_row_span = node
                .attr("rowspan")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                // 0 spans the rest of the row group.
                .min(65534);
            if node.element_name().is_some_and(|n| n.local == "canvas") {
                let side = |name, default: u32| {
                    let value = node.attr(name).and_then(|v| v.trim().parse::<u32>().ok());
                    value.unwrap_or(default) as f32
                };
                layout_box.bitmap = Some((side("width", 300), side("height", 150)));
            }
            if node.element_name().is_some_and(|n| n.local == "svg") {
                return Some(layout_box);
            }
            if let Some(ref form) = layout_box.form_state {
                match form.kind {
                    Some(FormControlKind::TextInput {
                        is_password,
                        is_textarea,
                    }) => {
                        if raw_children.is_empty() {
                            let val = node.attr("value").unwrap_or("");
                            let ph = node.attr("placeholder");
                            let (disp, is_ph) = if !val.is_empty() {
                                if is_password {
                                    ("•".repeat(val.chars().count()), false)
                                } else {
                                    (val.to_string(), false)
                                }
                            } else if let Some(placeholder) = ph {
                                (placeholder.to_string(), true)
                            } else {
                                (String::new(), false)
                            };
                            if !disp.is_empty() {
                                let mut text_style = style.clone();
                                if is_textarea {
                                    text_style.white_space = WhiteSpace::PreWrap;
                                }
                                if is_ph {
                                    text_style.text_fill_color = None;
                                    text_style.color = Color {
                                        r: 117,
                                        g: 117,
                                        b: 117,
                                        a: 255,
                                    };
                                }
                                let mut text_child =
                                    LayoutBox::new(Some(node_key), BoxType::Text, text_style);
                                text_child.text_content = Some(disp);
                                raw_children.push(text_child);
                            }
                        }
                    }
                    Some(FormControlKind::Button) => {
                        if raw_children.is_empty() {
                            let val = node.attr("value").unwrap_or(
                                if node
                                    .attr("type")
                                    .is_some_and(|t| t.eq_ignore_ascii_case("submit"))
                                {
                                    "Submit"
                                } else {
                                    ""
                                },
                            );
                            if !val.is_empty() {
                                let mut btn_text =
                                    LayoutBox::new(Some(node_key), BoxType::Text, style.clone());
                                btn_text.text_content = Some(val.to_string());
                                raw_children.push(btn_text);
                            }
                        }
                    }
                    Some(FormControlKind::Select) => {
                        let mut selected_text = None;
                        for ck in node.children() {
                            if let Some(cn) = doc.node(ck)
                                && cn
                                    .element_name()
                                    .is_some_and(|e| e.local.eq_ignore_ascii_case("option"))
                                && (doc.element_state(ck).checked || selected_text.is_none())
                            {
                                selected_text = cn.text().map(str::to_string).or_else(|| {
                                    cn.children()
                                        .next()
                                        .and_then(|tk| doc.node(tk))
                                        .and_then(|t| t.text().map(str::to_string))
                                });
                            }
                        }
                        if let Some(form) = &mut layout_box.form_state {
                            form.option_labels = longest_option_labels(doc, node_key);
                        }
                        raw_children.clear();
                        if let Some(opt_text) = selected_text {
                            let mut opt_child =
                                LayoutBox::new(Some(node_key), BoxType::Text, style.clone());
                            opt_child.text_content = Some(opt_text);
                            raw_children.push(opt_child);
                        }
                    }
                    _ => {}
                }
            }

            // Whitespace-only anonymous items between block/flex/grid/table children
            // do not generate boxes. Keep them inside an inline formatting context.
            layout_box.children = arrange_children(box_type, &style, raw_children);
            if box_type == BoxType::Table {
                resolve_table_borders(&mut layout_box);
            }
            Some(layout_box)
        }
        NodeKind::Text => {
            let text = node.text()?;
            if text.is_empty() {
                return None;
            }
            let mut style = style;
            // The style of the parent is shared unless there is something to change.
            if style.position != Position::Static {
                style.position = Position::Static;
            }
            let mut text_box = LayoutBox::new(Some(node_key), BoxType::Text, style);
            text_box.text_content = Some(text.to_string());
            Some(Box::new(text_box))
        }
        NodeKind::Document => {
            let root_style = ComputedStyle {
                display: Display::Block,
                ..Default::default()
            };
            let mut root_box = Box::new(LayoutBox::new(
                Some(node_key),
                BoxType::Block,
                root_style.clone(),
            ));
            root_box.is_root = true;
            root_box.children = raw_children;
            Some(root_box)
        }
        _ => None,
    }
}

/// The labels of the options in the `<select>` `key` that can be its widest. Measuring the few
/// with the most characters keeps long lists cheap.
fn longest_option_labels(doc: &impl DocumentView, key: NodeKey) -> Vec<String> {
    const MEASURED: usize = 8;
    let is = |key: NodeKey, name: &str| {
        doc.node(key)
            .and_then(|node| node.element_name())
            .is_some_and(|element| element.local.eq_ignore_ascii_case(name))
    };
    let children = |key: NodeKey| -> Vec<NodeKey> {
        doc.node(key)
            .map(|node| node.children().collect())
            .unwrap_or_default()
    };
    let mut labels: Vec<String> = children(key)
        .into_iter()
        .flat_map(|child| {
            if is(child, "optgroup") {
                children(child)
            } else {
                vec![child]
            }
        })
        .filter(|child| is(*child, "option"))
        .map(|option| {
            let text: String = children(option)
                .into_iter()
                .filter_map(|text| doc.node(text)?.text().map(str::to_string))
                .collect();
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect();
    labels.sort_by_key(|label| std::cmp::Reverse(label.chars().count()));
    labels.truncate(MEASURED);
    labels
}

// ---------------------------------------------------------------------------
// LAYOUT ENGINE CALCULATIONS
// ---------------------------------------------------------------------------
