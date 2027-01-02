#![forbid(unsafe_code)]

use acacia_core::Entity;
use acacia_script_rs::script::{ScriptCtx, Update, script};
use acacia_ui_api::{UIDocumentInstanceId, UIEvent, UIListenerOptions};
use acacia_ui_mount::UITextEditQueue;
use acacia_ui_mount::dom::{Document, Element, UICollectionRows};
use acacia_window::{
    PRIMARY_WINDOW_ID, TextInputClaims, TextInputOwner, WindowCommands, WindowInputFrames, WindowMenus, Windows,
};

mod app_menu;
mod commands;
mod keys;
mod menu;
pub mod state;
mod view;
use menu::PopupRequest;
use state::LauncherState;

#[derive(Clone, Default)]
struct ModalDialog {
    id: &'static str,
    element: Option<Entity>,
    open: bool,
}

impl ModalDialog {
    fn mount(&mut self, id: &'static str, document: &Document<'_>) {
        *self = Self {
            id,
            element: document.get_element_by_id(id).map(|el| el.entity()),
            open: false,
        };
    }

    fn follow(&mut self, event: &UIEvent) {
        if !self.id.is_empty()
            && event.authored_id() == self.id
            && event.event_type() == "toggle"
            && event.as_toggle().is_some_and(|toggle| !toggle.is_open)
        {
            self.open = false;
        }
    }

    fn changing(&self, wanted: bool) -> bool {
        self.element.is_some() && self.open != wanted
    }

    fn apply(&mut self, document: &Document<'_>, wanted: bool) {
        let Some(element) = self.element.and_then(|entity| document.get_element(entity)) else {
            return;
        };
        if self.open == wanted {
            return;
        }
        if wanted {
            let _ = element.show_modal();
        } else {
            let _ = element.close();
        }
        self.open = wanted;
    }
}

const LAUNCHER_EVENTS: &[&str] = &[
    "click",
    "command",
    "contextmenu",
    "input",
    "change",
    "submit",
    "focus",
    "blur",
    "toggle",
];

#[script]
#[derive(Clone, Default)]
pub struct LauncherShell {
    document: Option<(UIDocumentInstanceId, u32)>,
    revision: u64,
    pending_events: Vec<UIEvent>,
    collections: UICollectionRows,
    keys: keys::Keys,
    menu: menu::Menu,
    create_dialog: ModalDialog,
    rename_dialog: ModalDialog,
    /// Whether the window had focus at the last update, once it has said.
    window_focused: Option<bool>,
    /// Whether a text field had focus when the native menu was last set.
    menu_text_focused: Option<bool>,
}

impl LauncherShell {
    fn on_ui_event(&mut self, event: &mut UIEvent, _cx: &mut ScriptCtx) {
        self.pending_events.push(event.clone());
    }

    fn bind_listeners(&self, cx: &ScriptCtx, root: &Element<'_, '_>) {
        let options = UIListenerOptions::default()
            .with_capture(true)
            .with_passive(true)
            .with_once(false);
        for &event_type in LAUNCHER_EVENTS {
            let listener = cx.ui_listener(Self::on_ui_event);
            let _ = root.add_event_listener(event_type, options, listener);
        }
    }
}

impl Update for LauncherShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
        // A launcher field has the keyboard while the UI claims the window's
        // text input, which it does for as long as a text field has focus.
        let text_focused = cx
            .resource::<TextInputClaims>()
            .is_some_and(|claims| claims.get(PRIMARY_WINDOW_ID, TextInputOwner::UI).is_some());
        let (menu_actions, native_results) = cx
            .resource_mut::<WindowMenus>()
            .map(|mut menus| {
                if menus.native()
                    && (self.menu_text_focused != Some(text_focused) || menus.get(PRIMARY_WINDOW_ID).is_empty())
                {
                    menus.set(PRIMARY_WINDOW_ID, app_menu::build(text_focused));
                    self.menu_text_focused = Some(text_focused);
                }
                (
                    menus.take_actions(PRIMARY_WINDOW_ID),
                    menus.take_context_results(PRIMARY_WINDOW_ID),
                )
            })
            .unwrap_or_default();
        let mut quit_requested = false;
        let mut pending_edits = Vec::new();
        let mut open_settings = false;
        for action in menu_actions {
            if let Some(command) = app_menu::text_edit_command(&action) {
                pending_edits.push((PRIMARY_WINDOW_ID, command));
            } else if action == "settings" {
                open_settings = true;
            } else if action == "quit" {
                quit_requested = true;
            }
        }
        let text_edited = !pending_edits.is_empty();
        if text_edited && let Some(mut queue) = cx.resource_mut::<UITextEditQueue>() {
            for (window, command) in pending_edits {
                queue.push(window, command);
            }
        }
        if quit_requested && let Some(mut window_commands) = cx.resource_mut::<WindowCommands>() {
            window_commands.close();
        }
        if open_settings && let Some(mut state) = cx.resource_mut::<LauncherState>() {
            commands::run(&mut state, "tab-settings", None);
        }

        let canvas = cx.entity();
        let doc = cx.ui_document(canvas);
        let Some(((instance, generation), root)) = doc
            .document_instance()
            .zip(acacia_ui_mount::engine::document_generation(&doc))
            .zip(doc.root())
        else {
            if text_edited {
                acacia_ui_mount::engine::request_update_after(&doc, std::time::Duration::ZERO);
            }
            return;
        };
        let document = (instance, generation);
        let focused = doc.active_element().map(|el| el.entity());
        if self.document != Some(document) {
            self.bind_listeners(cx, &root);
        }
        let scale = cx
            .resource::<Windows>()
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID).map(|window| window.scale_factor))
            .unwrap_or(1.0);
        let (presses, window_focused, pointer) = cx
            .resource::<WindowInputFrames>()
            .and_then(|frames| {
                let frame = frames.get(PRIMARY_WINDOW_ID)?;
                let pointer = frame
                    .cursor_position()
                    .map(|point| [point[0] as f64 / scale, point[1] as f64 / scale])
                    .unwrap_or([0.0, 0.0]);
                Some((frame.key_presses().to_vec(), Some(frame.focused()), pointer))
            })
            .unwrap_or_else(|| (Vec::new(), None, [0.0, 0.0]));
        let events = std::mem::take(&mut self.pending_events);
        let Some(mut state) = cx.resource_mut::<LauncherState>() else {
            return;
        };
        state.poll();
        // Coming back to the window rescans the projects, which may have
        // changed on disk while it was away.
        if self.window_focused == Some(false) && window_focused == Some(true) {
            state.rescan();
        }
        self.window_focused = window_focused;
        let modal_was_open = state.controller.wizard().open || state.rename.open;
        for event in events {
            self.keys.follow(&mut state, &event);
            self.menu.follow(&event, &mut state);
            self.create_dialog.follow(&event);
            self.rename_dialog.follow(&event);
            commands::dispatch(&mut state, &event);
        }
        let popup_request = self.menu.finish_batch(&mut state, native_results);
        if !modal_was_open {
            self.keys.press(&mut state, &presses, focused);
        }
        let clipboard = state.clipboard.take();
        let create_open = state.controller.wizard().open;
        let rename_open = state.rename.open;
        let view = (self.document != Some(document) || self.revision != state.revision)
            .then(|| view::View::from_state(&state));
        self.revision = state.revision;
        drop(state);
        match popup_request {
            PopupRequest::None => {}
            PopupRequest::CloseAuthored => self.menu.close_authored(),
            PopupRequest::NativeOrAuthored { target_path, menu } => {
                if let Some(mut menus) = cx.resource_mut::<WindowMenus>()
                    && let Some(id) = menus.open_context(PRIMARY_WINDOW_ID, pointer, menu, false)
                {
                    self.menu.opened_native(id, target_path);
                }
            }
        }
        if let Some(text) = clipboard {
            copy(cx, text);
        }
        if view.is_none()
            && !self.keys.focusing()
            && !self.menu.changing()
            && !self.create_dialog.changing(create_open)
            && !self.rename_dialog.changing(rename_open)
            && !text_edited
        {
            return;
        }
        if self.document != Some(document) {
            self.collections.clear();
            self.keys.mount(&doc);
            self.menu.mount(&doc);
            self.create_dialog.mount("new-project-sheet", &doc);
            self.rename_dialog.mount("rename-project-sheet", &doc);
        }
        if let Some(view) = view {
            view.publish(&doc, &mut self.collections);
        }
        if text_edited {
            acacia_ui_mount::engine::request_update_after(&doc, std::time::Duration::ZERO);
        }
        self.keys.focus(&doc);
        self.menu.apply(&doc);
        self.create_dialog.apply(&doc, create_open);
        self.rename_dialog.apply(&doc, rename_open);
        self.document = Some(document);
    }
}

/// Hand `text` to the window clipboard. The input frames record the pending
/// write and the window commands carry it to the platform; the script holds
/// one resource at a time, so the command waits in a local queue between them.
fn copy(cx: &mut ScriptCtx, text: String) {
    let mut queued = WindowCommands::default();
    if let Some(mut frames) = cx.resource_mut::<WindowInputFrames>() {
        frames.write_clipboard_text(PRIMARY_WINDOW_ID, &mut queued, text);
    }
    if let Some(mut commands) = cx.resource_mut::<WindowCommands>() {
        commands.queue.append(&mut queued.queue);
    }
}
