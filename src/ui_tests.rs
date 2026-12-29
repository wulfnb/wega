#[test]
fn chrome_fonts_rasterize_with_wega_features() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.label("Wega Browser — Google HTTPS");
    });
    assert!(!output.shapes.is_empty());
    assert!(
        !output.textures_delta.set.is_empty(),
        "The font atlas must contain rasterized text"
    );
    output.textures_delta.clear();
}

#[test]
fn custom_toolbar_controls_expose_names_and_keyboard_actions() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        super::icon(ui, "↻", "Reload page");
    });
    output.textures_delta.clear();
    let update = output.platform_output.accesskit_update.unwrap();
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Reload page"))
        .expect("Accessible toolbar label");
    assert_eq!(node.1.role(), egui::Role::Button);
    assert!(node.1.supports_action(egui::accesskit::Action::Click));
}

/// Symbols the interface shows as text. Others must be drawn with `paint_icon`: a character
/// missing from the built-in fonts shows as an empty box.
#[test]
fn symbols_shown_as_text_exist_in_the_built_in_fonts() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut missing = String::new();
        for symbol in "…·–—•×−+›»".chars() {
            for font in [
                egui::FontId::proportional(13.0),
                egui::FontId::monospace(13.0),
            ] {
                if !ui.fonts_mut(|fonts| fonts.has_glyph(&font, symbol)) {
                    missing.push(symbol);
                }
            }
        }
        assert_eq!(missing, "");
    });
    output.textures_delta.clear();
}
