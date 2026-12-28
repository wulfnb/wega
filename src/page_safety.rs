//! Confirm destructive actions when the document reports edits, or cannot be queried.
use crate::browser::Browser;

#[derive(Clone)]
pub(crate) enum Action {
    Close(u64),
    Discard(u64),
    Navigate(u64, wega::navigation::Command),
    /// Reload a page that answered a POST form, sending the form again.
    Resubmit(u64),
    Quit,
}

pub(crate) struct Check {
    action: Action,
    request: u64,
    waiting: std::collections::HashSet<u64>,
    dirty: bool,
    pub deadline: std::time::Instant,
}

impl Browser {
    pub(crate) fn confirm_page_action(&mut self, action: Action) -> bool {
        // Repeated close requests must not replace a pending decision.
        if self.destructive_action.is_some() || self.page_check.is_some() {
            return true;
        }
        let key = match &action {
            Action::Close(key)
            | Action::Discard(key)
            | Action::Navigate(key, _)
            | Action::Resubmit(key) => Some(*key),
            Action::Quit => None,
        };
        let tabs: Vec<_> = self
            .session()
            .tabs()
            .iter()
            .filter(|tab| {
                key.is_none_or(|key| tab.key == key)
                    && wega::lifecycle::requires_state_check(tab.loaded(), &tab.url())
            })
            .map(|tab| tab.key)
            .collect();
        if tabs.is_empty() {
            return false;
        }
        self.page_check_id = self.page_check_id.wrapping_add(1);
        let request = self.page_check_id;
        self.page_check = Some(Check {
            action,
            request,
            waiting: tabs.iter().copied().collect(),
            dirty: false,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(2),
        });
        for key in tabs {
            let tab = self
                .session()
                .tabs()
                .iter()
                .find(|tab| tab.key == key)
                .unwrap();
            if let Some(page) = &tab.wega {
                if page
                    .send(wega::engine_protocol::Command::CheckPageState(request))
                    .is_err()
                {
                    self.page_state_result(request, key, true);
                }
            } else {
                self.page_state_result(request, key, true);
            }
        }
        true
    }

    pub(crate) fn page_state_result(&mut self, request: u64, key: u64, dirty: bool) {
        let Some(check) = &mut self.page_check else {
            return;
        };
        if request != check.request || !check.waiting.remove(&key) {
            return;
        }
        check.dirty |= dirty;
        if !check.waiting.is_empty() {
            return;
        }
        self.finish_page_check();
    }

    fn finish_page_check(&mut self) {
        let Some(check) = self.page_check.take() else {
            return;
        };
        self.destructive_action = Some(check.action);
        if !check.dirty {
            self.answer_page_action(true);
        }
        self.window.request_redraw();
    }

    pub(crate) fn expire_page_check(&mut self) {
        if let Some(check) = &mut self.page_check
            && check.deadline <= std::time::Instant::now()
        {
            check.dirty = true;
            self.finish_page_check();
        }
    }

    pub(crate) fn request_quit(&mut self) {
        if !self.confirm_page_action(Action::Quit) {
            self.quit_requested = true;
        }
    }

    pub(crate) fn answer_page_action(&mut self, proceed: bool) {
        let Some(action) = self.destructive_action.take() else {
            return;
        };
        if !proceed {
            if matches!(action, Action::Navigate(key, _) if key == self.tab().key) {
                self.chrome.address = self.tab().url();
                self.chrome.last_url = self.chrome.address.clone();
            }
            return;
        }
        let key = match action {
            Action::Quit => {
                self.quit_requested = true;
                return;
            }
            Action::Close(key)
            | Action::Discard(key)
            | Action::Navigate(key, _)
            | Action::Resubmit(key) => key,
        };
        // Resolve identity at decision time; indices may change while a prompt is open.
        let Some(index) = self.session().tabs().iter().position(|tab| tab.key == key) else {
            return;
        };
        match action {
            Action::Close(_) => self.close_tab_confirmed(index),
            Action::Discard(_) => {
                self.discard_tab_confirmed(index);
            }
            Action::Navigate(_, command) => {
                self.select_tab(index);
                if let Err(error) = self.dispatch_navigation_confirmed(command) {
                    self.status = Some(error);
                }
                self.changed();
            }
            Action::Resubmit(_) => {
                self.select_tab(index);
                if let Some(page) = &mut self.tab_mut().wega
                    && let Err(error) = page.resubmit()
                {
                    self.status = Some(error);
                }
                self.window.request_redraw();
            }
            Action::Quit => unreachable!(),
        }
    }

    pub(crate) fn page_safety_ui(&mut self, ctx: &egui::Context) {
        let fresh = self.prepare_dialog(ctx, "page-state-protection");
        let label = match self.destructive_action {
            Some(Action::Close(_)) => "Close tab",
            Some(Action::Discard(_)) => "Unload tab",
            Some(Action::Navigate(_, _)) => "Leave page",
            Some(Action::Resubmit(_)) => "Send again",
            _ => "Quit browser",
        };
        let (heading, detail, stay) = if matches!(
            self.destructive_action,
            Some(Action::Resubmit(_))
        ) {
            (
                "Send the form again?",
                "This page is the answer to a form you sent. Reloading sends the same information again, which can repeat an action such as a purchase.",
                "Cancel",
            )
        } else {
            (
                "Unsaved changes may be lost",
                "This action discards the live page state. Save your work before continuing. Restoring a tab only reloads its address.",
                "Keep working",
            )
        };
        let mut answer = crate::ux::escape(ctx).then_some(false);
        egui::Modal::new(egui::Id::unique("page-state-protection")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(heading);
            ui.label(detail);
            ui.horizontal(|ui| {
                let cancel = ui.button(stay);
                if fresh {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    answer = Some(false);
                }
                if ui.button(label).clicked() {
                    answer = Some(true);
                }
            });
        });
        if let Some(proceed) = answer {
            self.answer_page_action(proceed);
            self.finish_dialog(ctx);
        }
    }
}
