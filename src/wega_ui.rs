use crate::browser::Browser;

/// A CSS cursor keyword as the closest egui cursor.
fn cursor_icon(name: &str) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match name {
        "pointer" => C::PointingHand,
        "text" | "vertical-text" => C::Text,
        "wait" => C::Wait,
        "progress" => C::Progress,
        "help" => C::Help,
        "crosshair" => C::Crosshair,
        "move" | "all-scroll" => C::Move,
        "grab" => C::Grab,
        "grabbing" => C::Grabbing,
        "not-allowed" | "no-drop" => C::NotAllowed,
        "copy" => C::Copy,
        "alias" => C::Alias,
        "cell" => C::Cell,
        "context-menu" => C::ContextMenu,
        "zoom-in" => C::ZoomIn,
        "zoom-out" => C::ZoomOut,
        "none" => C::None,
        "col-resize" | "ew-resize" | "e-resize" | "w-resize" => C::ResizeHorizontal,
        "row-resize" | "ns-resize" | "n-resize" | "s-resize" => C::ResizeVertical,
        "nesw-resize" | "ne-resize" | "sw-resize" => C::ResizeNeSw,
        "nwse-resize" | "nw-resize" | "se-resize" => C::ResizeNwSe,
        _ => C::Default,
    }
}
fn modifier_bits(modifiers: egui::Modifiers) -> u8 {
    u8::from(modifiers.shift)
        | u8::from(modifiers.ctrl) << 1
        | u8::from(modifiers.alt) << 2
        | u8::from(modifiers.mac_cmd || (modifiers.command && !modifiers.ctrl)) << 3
}
fn button_index(button: egui::PointerButton) -> u8 {
    match button {
        egui::PointerButton::Primary => 0,
        egui::PointerButton::Middle => 1,
        egui::PointerButton::Secondary => 2,
        egui::PointerButton::Extra1 => 3,
        egui::PointerButton::Extra2 => 4,
    }
}

impl Browser {
    pub(crate) fn engine_badge(&mut self, ui: &mut egui::Ui) {
        crate::components::chip(ui, true, "Wega").on_hover_text("Wega standalone engine");
    }
    pub(crate) fn pump_wega(&mut self) {
        let active = self.session().active();
        let mut notices = vec![];
        let mut native = vec![];
        let mut visits = vec![];
        let mut checks = vec![];
        for (index, tab) in self.session().tabs().iter().enumerate() {
            let Some(page) = &tab.wega else { continue };
            let mut state = page
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let expired = state.expire_requests();
            checks.extend(
                state
                    .take_page_checks()
                    .into_iter()
                    .map(|(request, dirty)| (request, tab.key, dirty)),
            );
            if let Some(visit) = state.visited.take() {
                visits.push(visit);
            }
            if index == active {
                notices.extend(state.notices.drain(..));
            }
            native.extend(
                state
                    .take_native_events(index == active)
                    .into_iter()
                    .map(|(requester, event)| (tab.key, requester, event)),
            );
            drop(state);
            page.cancel_queued(expired);
        }
        for (request, key, dirty) in checks {
            self.page_state_result(request, key, dirty);
        }
        for (owner, requester, event) in native {
            use wega::engine_protocol::ContentEvent;
            let Some(index) = self.session().tabs().iter().position(|tab| {
                tab.key == owner
                    && tab.wega.as_ref().is_some_and(|page| {
                        page.state
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .accepts_requester(&requester)
                    })
            }) else {
                continue;
            };
            match event {
                ContentEvent::Notice(message) => notices.push(message),
                ContentEvent::Compatibility(reason) => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    let mut state = page
                        .state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if state.accepts_requester(&requester) && !state.fallback_reported {
                        state.compatibility.get_or_insert(reason);
                    }
                }
                ContentEvent::Cursor(cursor) => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    let mut state = page
                        .state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if state.accepts_requester(&requester) {
                        state.cursor = Some(cursor);
                    }
                }
                ContentEvent::Status(status) => {
                    if self.tab().key == owner {
                        self.status = status;
                    }
                }
                ContentEvent::Favicon(favicon_url) => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    let tab_url = page.url();
                    if let Some(gui) = &self.gui
                        && let Some(icon) = self
                            .profile()
                            .favicons
                            .get(&tab_url)
                            .or_else(|| self.profile().favicons.get(&favicon_url))
                        && let Some((width, height, pixels)) = crate::browser::decode_favicon(icon)
                    {
                        let image =
                            egui::ColorImage::from_rgba_unmultiplied([width, height], &pixels);
                        self.favicons.insert(
                            tab_url,
                            gui.egui_ctx.load_texture(
                                "favicon",
                                image,
                                egui::TextureOptions::LINEAR,
                            ),
                        );
                        self.window.request_redraw();
                    }
                }
                ContentEvent::PermissionPrompt(request) => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    if request.document == requester.document
                        && request.session == requester.session
                        && request.origin == requester.principal.origin
                    {
                        if let Some(sender) = page.command_sender() {
                            let origin = match &requester.principal.origin {
                                wega::engine_protocol::authority::Origin::Tuple(origin) => {
                                    origin.clone()
                                }
                                _ => String::new(),
                            };
                            let responder = crate::permission_adapter::Permission {
                                sender,
                                state: page.state.clone(),
                                requester: requester.clone(),
                                id: request.id,
                                feature: request.feature,
                            };
                            if !wega::engine_protocol::authority::can_request_permission(&requester)
                                || self
                                    .profile()
                                    .policy
                                    .permission_blocked(&origin, request.feature.as_str())
                            {
                                wega::permissions::PermissionPort::respond(responder, false);
                                continue;
                            }
                            self.dialogs.permissions.push(
                                origin,
                                request.feature.to_string(),
                                responder,
                            );
                        }
                    }
                }
                ContentEvent::MediaSession(event) => {
                    let media = self.features.media.entry(owner).or_default();
                    media.update(event);
                    self.features.media_owner = Some(owner);
                    self.native_media.update(media);
                }
                ContentEvent::PermissionRevoked { feature, .. } => {
                    if let Some(page) = &self.session().tabs()[index].wega {
                        page.state
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .grants
                            .remove(&feature);
                    }
                }
                ContentEvent::NotificationShow { title, options, .. } => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    let state = page
                        .state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if !state.accepts_requester(&requester)
                        || !state.grants.contains(
                            &wega::engine_protocol::permissions::PermissionFeature::Notifications,
                        )
                    {
                        continue;
                    }
                    drop(state);
                    let origin = match &requester.principal.origin {
                        wega::engine_protocol::authority::Origin::Tuple(origin) => origin.clone(),
                        _ => continue,
                    };
                    if let Err(error) = crate::native_notifications::show(
                        crate::native_notifications::Notification {
                            title,
                            body: options.body.unwrap_or_default(),
                            tag: options.tag.unwrap_or_default(),
                        },
                        &origin,
                    ) {
                        notices.push(error);
                    }
                }
                ContentEvent::Authentication { url, realm } => {
                    if let Ok(target) = url::Url::parse(&url) {
                        let prompt_title = realm
                            .unwrap_or_else(|| target.host_str().unwrap_or("Website").to_string());
                        self.dialogs.push_prompt(crate::capabilities::Prompt {
                            origin: target.origin().ascii_serialization(),
                            title: format!("Authentication required: {prompt_title}"),
                            detail: format!("The server at {url} requires authentication."),
                            decision: crate::capabilities::Decision::External(target.clone()),
                        });
                    }
                }
                ContentEvent::Accessibility(json) => {
                    if let Ok(update) = serde_json::from_str::<accesskit::TreeUpdate>(&json)
                        && let Some(gui) = self.gui.as_mut()
                        && let Some(adapter) = gui.egui_winit.accesskit.as_mut()
                    {
                        adapter.update_if_active(|| update);
                    }
                }
                ContentEvent::FileDialog {
                    id,
                    multiple,
                    accept,
                } => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    let mut dialog = rfd::FileDialog::new()
                        .set_parent(self.window.as_ref())
                        .set_title("Choose file for website");
                    if !accept.is_empty() {
                        let extensions: Vec<&str> =
                            accept.iter().map(|s| s.trim_start_matches('.')).collect();
                        dialog = dialog.add_filter("Allowed Files", &extensions);
                    }
                    let paths: Vec<String> = if multiple {
                        dialog
                            .pick_files()
                            .unwrap_or_default()
                            .into_iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect()
                    } else {
                        dialog
                            .pick_file()
                            .into_iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect()
                    };
                    page.select_files(id, paths);
                }
                ContentEvent::ClipboardWrite(text) => {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(text);
                    }
                }
                ContentEvent::FindResult {
                    active_match_ordinal,
                    number_of_matches,
                    query,
                } => {
                    let page = self.session().tabs()[index].wega.as_ref().unwrap();
                    if let Ok(mut state) = page.state.lock() {
                        state.find_result =
                            Some((active_match_ordinal, number_of_matches, query.clone()));
                    }
                    if number_of_matches == 0 {
                        *self.features.find_status.borrow_mut() = "No matches".to_string();
                    } else {
                        *self.features.find_status.borrow_mut() =
                            format!("{active_match_ordinal} of {number_of_matches}");
                    }
                }
                event => {
                    let selected = self.tab().key;
                    self.select_tab(index);
                    let mut opened = false;
                    match event {
                        ContentEvent::Download { url, .. } => {
                            let cookies = self.tab().wega.as_ref().unwrap().download_cookies(&url);
                            let connections = self.download_ui.connections;
                            let message = match cookies.and_then(|cookies| {
                                self.start_download(&url, "", connections, cookies)
                            }) {
                                Ok(()) => format!("Downloading {url}"),
                                Err(error) => error,
                            };
                            self.notify(crate::ux::Severity::Info, message, None);
                        }
                        ContentEvent::ActivatedOpenWindow { url, .. } => {
                            match url::Url::parse(&url) {
                                Ok(parsed) if matches!(parsed.scheme(), "http" | "https") => {
                                    self.add_tab(&url);
                                    opened = true;
                                }
                                _ => self.notify(
                                    crate::ux::Severity::Warning,
                                    "The page tried to open an unsupported address.",
                                    None,
                                ),
                            }
                        }
                        ContentEvent::TraverseUnhandled(delta) => {
                            for _ in 0..delta.unsigned_abs().min(8) {
                                self.traverse(delta > 0);
                            }
                        }
                        ContentEvent::SubmitForm { url: address, form } => {
                            // Submitting saves the page's edits, so there is no
                            // unsaved-changes question here.
                            match url::Url::parse(&address) {
                                Ok(url) if matches!(url.scheme(), "http" | "https") => {
                                    if form == 0 {
                                        self.navigate_confirmed(url.as_str())
                                    } else {
                                        self.submit_form(url, form)
                                    }
                                }
                                _ => self.notify(
                                    crate::ux::Severity::Warning,
                                    "This navigation is unavailable.",
                                    None,
                                ),
                            }
                        }
                        ContentEvent::Navigate(address) => {
                            let current = self.current_url();
                            match url::Url::parse(&address) {
                                Ok(url)
                                    if wega::navigation::content_navigation_allowed(
                                        &url,
                                        current.as_ref(),
                                    ) && matches!(url.scheme(), "http" | "https" | "file") =>
                                {
                                    self.navigate(&address)
                                }
                                Ok(url)
                                    if matches!(
                                        url.scheme(),
                                        "mailto" | "tel" | "sms" | "zoommtg"
                                    ) =>
                                {
                                    let origin = current
                                        .as_ref()
                                        .map(|u| u.origin().ascii_serialization())
                                        .unwrap_or_else(|| "null".into());
                                    self.dialogs.push_prompt(crate::capabilities::Prompt {
                                        origin,
                                        title: "Open another application?".into(),
                                        detail: url.to_string(),
                                        decision: crate::capabilities::Decision::External(url),
                                    });
                                }
                                _ => self.notify(
                                    crate::ux::Severity::Warning,
                                    "This navigation is unavailable.",
                                    None,
                                ),
                            }
                        }
                        _ => {}
                    }
                    if !opened
                        && let Some(previous) = self
                            .session()
                            .tabs()
                            .iter()
                            .position(|tab| tab.key == selected)
                    {
                        self.select_tab(previous);
                    }
                }
            }
        }
        for message in notices {
            self.notify(crate::ux::Severity::Warning, message, None);
        }
        for (url, title) in visits {
            self.apply(wega::application::Command::Visit(
                crate::profile::Bookmark {
                    url,
                    title,
                    visited_at: crate::profile::visit_time(),
                    visit_count: 0,
                },
            ));
        }
    }
    pub(crate) fn wega_viewport(&mut self, ui: &mut egui::Ui, rect: egui::Rect, outer: egui::Rect) {
        let failed = self.tab().wega.as_ref().is_some_and(|p| {
            p.state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .lifecycle
                .failed()
        });
        if failed {
            let reason = self.tab().wega.as_ref().and_then(|page| {
                page.state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .recovery_reason
                    .clone()
            });
            if let Some(page) = self.wega_mut() {
                page.texture = None;
            }
            let mut restart = false;
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.heading("Wega engine stopped");
                    ui.label("This tab can be restarted without closing the browser.");
                    if let Some(reason) = &reason {
                        ui.label(reason);
                    }
                    ui.horizontal(|ui| {
                        restart = ui
                            .add(crate::components::primary_button(ui, "Restart Wega"))
                            .clicked();
                    });
                })
            });
            if restart {
                let url = self.tab().url();
                self.tab_mut().wega.take();
                if let Err(error) =
                    self.dispatch_navigation_confirmed(wega::navigation::Command::Load(url))
                {
                    self.status = Some(error);
                }
            }
            return;
        }
        let scale = ui.ctx().pixels_per_point();
        let mut width = (rect.width() * scale).round().max(1.0) as u32;
        let mut height = (rect.height() * scale).round().max(1.0) as u32;
        // Bound pixel storage; scale down very large displays instead of overflowing IPC.
        let factor = ((wega::engine_protocol::MAX_PIXELS as f64 / (width as f64 * height as f64))
            .min(1.0))
        .sqrt() as f32;
        width = (width as f32 * factor).floor().max(1.0) as u32;
        height = (height as f32 * factor).floor().max(1.0) as u32;
        let dark = self
            .profile()
            .theme
            .dark(self.window.theme() != Some(winit::window::Theme::Light));
        let context = ui.ctx().clone();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Wega web page."));
        // Browser-owned DevTools state is read before the page is borrowed.
        let picker = self.devtools_picker_active();
        let overlay = self.devtools_overlay_plans();
        let mut picker_events: Vec<PickerEvent> = Vec::new();
        let entered = picker && self.devtools.geometry.take_entered();
        let Some(page) = self.wega_mut() else { return };
        if entered {
            // Inspect Element just started: the page's pointer is gone, no hover or press state.
            page.pointer("leave", (0.0, 0.0), (0, 0), 0, (0.0, 0.0));
        }
        let _ = page.resize(width, height, scale * factor, dark);
        let frame = page
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .frame
            .take();
        if let Some((width, height, rgba)) = frame {
            let image =
                egui::ColorImage::from_rgba_premultiplied([width as usize, height as usize], &rgba);
            if let Some(texture) = &mut page.texture {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                page.texture =
                    Some(context.load_texture("wega-page", image, egui::TextureOptions::LINEAR));
            }
        }
        if let Some(texture) = &page.texture {
            ui.painter()
                .rect_filled(rect, 0.0, crate::capture::canvas_color(dark));
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            // Inspect Element overlay: browser-owned, above the page texture, never in the page.
            for (plan, strong) in &overlay {
                crate::devtools_overlay::paint(ui.painter(), rect, page.zoom, plan, *strong);
            }
        } else {
            // Theme surface while the engine starts, instead of a white flash.
            let colors = crate::theme::palette(ui.ctx());
            ui.painter().rect_filled(rect, 0.0, colors.inset);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading Wega engine…",
                egui::FontId::proportional(16.0),
                colors.muted,
            );
        }
        // Pointer input in viewport CSS pixels: moves, presses, releases and wheel.
        let zoom = page.zoom;
        let local = |position: egui::Pos2| {
            let point = position - rect.min;
            (point.x / zoom, point.y / zoom)
        };
        let (events, pressed_buttons, hovered) = ui.input(|input| {
            let buttons = [
                egui::PointerButton::Primary,
                egui::PointerButton::Secondary,
                egui::PointerButton::Middle,
            ]
            .iter()
            .filter(|b| input.pointer.button_down(**b))
            .fold(0u8, |bits, b| {
                bits | match b {
                    egui::PointerButton::Primary => 1,
                    egui::PointerButton::Secondary => 2,
                    _ => 4,
                }
            });
            (input.events.clone(), buttons, input.pointer.hover_pos())
        });
        let inside = |position: egui::Pos2| rect.contains(position);
        let mut pressed = false;
        for event in events {
            match event {
                egui::Event::PointerMoved(position)
                    if picker && (inside(position) || pressed_buttons != 0) =>
                {
                    let (x, y) = local(position);
                    picker_events.push(if inside(position) {
                        PickerEvent::Hover(x, y)
                    } else {
                        PickerEvent::Left
                    });
                }
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: down,
                    ..
                } if picker && inside(pos) => {
                    // Consumed: the page sees neither the press nor the release. A primary
                    // press selects.
                    if down && button == egui::PointerButton::Primary {
                        let (x, y) = local(pos);
                        picker_events.push(PickerEvent::Click(x, y));
                    }
                }
                egui::Event::PointerGone if picker => picker_events.push(PickerEvent::Left),
                egui::Event::PointerMoved(position) if inside(position) || pressed_buttons != 0 => {
                    page.pointer("move", local(position), (0, pressed_buttons), 0, (0.0, 0.0));
                }
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: down,
                    modifiers,
                } if inside(pos) || !down => {
                    pressed |= down;
                    page.pointer(
                        if down { "down" } else { "up" },
                        local(pos),
                        (button_index(button), pressed_buttons),
                        modifier_bits(modifiers),
                        (0.0, 0.0),
                    );
                }
                egui::Event::PointerGone => {
                    page.pointer("leave", (0.0, 0.0), (0, 0), 0, (0.0, 0.0))
                }
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } if hovered.is_some_and(inside) => {
                    let position = local(hovered.unwrap_or(rect.min));
                    let scale = match unit {
                        egui::MouseWheelUnit::Point => 1.0 / zoom,
                        egui::MouseWheelUnit::Line => 40.0,
                        egui::MouseWheelUnit::Page => rect.height() / zoom,
                    };
                    // egui's wheel delta is positive upwards; DOM deltas are positive downwards.
                    page.pointer(
                        "wheel",
                        position,
                        (0, pressed_buttons),
                        modifier_bits(modifiers),
                        ((-delta.x * scale) as f64, (-delta.y * scale) as f64),
                    );
                }
                _ => {}
            }
        }
        if response.hovered() {
            let cursor = page
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .cursor
                .clone();
            if let Some(cursor) = cursor {
                context.set_cursor_icon(cursor_icon(&cursor));
            }
        }
        for event in picker_events {
            match event {
                PickerEvent::Hover(x, y) => self.devtools.geometry.hover_at(x, y),
                PickerEvent::Click(x, y) => self.devtools.geometry.click_at(x, y),
                PickerEvent::Left => self.devtools.geometry.pointer_left(),
            }
        }
        self.wega_dialog(&context);
        if pressed || response.clicked() {
            self.chrome.page_focused = true;
            context.memory_mut(|m| m.surrender_focus(egui::Id::unique("address")));
        }
        if !self.fullscreen {
            crate::ui::page_corners(ui.painter(), rect);
        }
        ui.allocate_rect(outer, egui::Sense::hover());
    }
    /// A page dialog, answered back to the worker that waits for it.
    fn wega_dialog(&mut self, context: &egui::Context) {
        let Some(page) = self.wega_mut() else { return };
        let dialog = page
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .dialog
            .clone();
        let Some(dialog) = dialog else { return };
        if page.dialog_input_for != Some(dialog.id) {
            page.dialog_input_for = Some(dialog.id);
            page.dialog_input = if dialog.kind == "prompt" {
                dialog.default.clone()
            } else {
                String::new()
            };
        }
        let mut answer = None;
        egui::Window::new("This page says")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.label(match &dialog.requester.principal.origin {
                    wega::engine_protocol::authority::Origin::Tuple(origin) => origin.as_str(),
                    wega::engine_protocol::authority::Origin::Opaque => {
                        "Page with an opaque or unverified origin"
                    }
                });
                ui.label(&dialog.message);
                if dialog.kind == "prompt" {
                    ui.text_edit_singleline(&mut page.dialog_input);
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(Some(match dialog.kind.as_str() {
                            "confirm" => "true".to_owned(),
                            "prompt" => page.dialog_input.clone(),
                            _ => String::new(),
                        }));
                    }
                    if dialog.kind != "alert" && ui.button("Cancel").clicked() {
                        answer = Some(None);
                    }
                });
            });
        if let Some(value) = answer {
            page.answer_dialog(dialog.context, dialog.id, value);
        }
    }
}

/// Pointer input consumed by Inspect Element mode instead of being forwarded to the page.
enum PickerEvent {
    Hover(f32, f32),
    Click(f32, f32),
    Left,
}
