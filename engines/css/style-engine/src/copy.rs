//! Copying one computed property between styles, for `inherit` and `initial`.
//!
//! Reference (concepts, not code): Stylo `properties/cascade.rs`.
use crate::*;
use wega_css_values::*;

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
    copy! { "display"=>display,"position"=>position,"box-sizing"=>box_sizing,"aspect-ratio"=>aspect_ratio,
    "color"=>color,"background-color"=>background_color,"background"=>background_color,
    "width"=>width,"height"=>height,"min-width"=>min_width,"max-width"=>max_width,"min-height"=>min_height,"max-height"=>max_height,
    "margin"=>margin,"padding"=>padding,"border"=>borders,"font-size"=>font_size,"font-family"=>font_family,
    "letter-spacing"=>letter_spacing,"font-size-adjust"=>font_size_adjust,"text-wrap"=>text_balance,"text-wrap-style"=>text_balance,"word-spacing"=>word_spacing,"font-weight"=>font_weight,"font-style"=>font_italic,"white-space"=>white_space,"text-align"=>text_align,
    "opacity"=>opacity,"visibility"=>visible,"border-collapse"=>border_collapse,"border-spacing"=>border_spacing,"caption-side"=>caption_bottom,"empty-cells"=>empty_cells_hide,"table-layout"=>table_fixed,"pointer-events"=>pointer_events,"cursor"=>cursor,"content"=>content,"quotes"=>quotes,"top"=>top,"right"=>right,"bottom"=>bottom,"left"=>left,"z-index"=>z_index,
    "transform"=>transform,"transform-origin"=>transform_origin,"translate"=>translate,"rotate"=>rotate,"scale"=>scale,"box-shadow"=>box_shadow,"filter"=>filter,"background-clip"=>background_clip_text,
    "-webkit-text-fill-color"=>text_fill_color,"border-radius"=>border_radii,
    "overflow-x"=>overflow_x,"overflow-y"=>overflow_y,"flex-direction"=>flex_direction,
    "flex-grow"=>flex_grow,"flex-shrink"=>flex_shrink,"flex-basis"=>flex_basis,"align-items"=>align_items,"align-self"=>align_self,"justify-items"=>justify_items,"justify-self"=>justify_self,"order"=>order,"grid-row"=>grid_row,"grid-column"=>grid_column,"grid-template-columns"=>grid_template_columns,"grid-template-rows"=>grid_template_rows,"grid-template-areas"=>grid_template_areas,"grid-auto-columns"=>grid_auto_columns,"grid-auto-rows"=>grid_auto_rows,"grid-auto-flow"=>grid_auto_flow,"justify-content"=>justify_content,"align-content"=>align_content,"writing-mode"=>writing_mode,"direction"=>direction_rtl,"object-fit"=>object_fit,"object-position"=>object_position,"vertical-align"=>vertical_align }
    if prop == "line-height" {
        target.line_height = source.line_height;
        target.line_height_factor = source.line_height_factor;
        target.line_height_normal = source.line_height_normal;
    }
    if prop == "width" {
        target.width_of_content = source.width_of_content;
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
