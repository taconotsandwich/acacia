#![forbid(unsafe_code)]

use acacia_core::Entity;
use acacia_script_rs::script::{ScriptCtx, UIListener, Update, script};
use acacia_ui_api::{UICommandId, UICommandResultValueData, UIDocumentInstanceId, UIListenerOptions};
use acacia_ui_mount::UITextEditQueue;
use acacia_ui_script::{UICollectionRows, UIEvent, UIPresentationCommands, UIPresentationSnapshot};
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

pub(crate) fn wire_to_entity(bits: u64) -> Entity {
    if bits == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(bits as u32, (bits >> 32) as u32)
    }
}

#[derive(Clone, Default)]
struct CreateDialog {
    element: Option<Entity>,
    lookup: Option<UICommandId>,
    open: bool,
}

impl CreateDialog {
    fn mount(&mut self, commands: &mut UIPresentationCommands, document: UIDocumentInstanceId) {
        *self = Self {
            lookup: Some(commands.find_element(document, "new-project-sheet")),
            ..Self::default()
        };
    }

    fn poll(&mut self, snapshot: &UIPresentationSnapshot) {
        if let Some(result) = self.lookup.and_then(|lookup| snapshot.result(lookup)) {
            if let Ok(UICommandResultValueData::Element(bits)) = result.value.data() {
                self.element = Some(wire_to_entity(bits));
            }
            self.lookup = None;
        }
    }

    fn follow(&mut self, event: &UIEvent) {
        if event.authored_id() == "new-project-sheet"
            && event.event_type() == "toggle"
            && event.as_toggle().is_some_and(|toggle| !toggle.is_open)
        {
            self.open = false;
        }
    }

    fn changing(&self, wanted: bool) -> bool {
        self.element.is_some() && self.open != wanted
    }

    fn apply(&mut self, commands: &mut UIPresentationCommands, wanted: bool) {
        let Some(element) = self.element else {
            return;
        };
        if self.open == wanted {
            return;
        }
        if wanted {
            commands.open_modal(element, None);
        } else {
            commands.close_popup(element);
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
    "focus",
    "blur",
    "toggle",
];

#[script(access(
    resource_read(UIPresentationSnapshot, Windows, TextInputClaims),
    resource_write(
        LauncherState,
        UIPresentationCommands,
        UITextEditQueue,
        WindowInputFrames,
        WindowCommands,
        WindowMenus
    )
))]
#[derive(Clone, Default)]
pub struct LauncherShell {
    document: Option<(UIDocumentInstanceId, u32)>,
    revision: u64,
    pending_events: Vec<UIEvent>,
    collections: UICollectionRows,
    keys: keys::Keys,
    menu: menu::Menu,
    create_dialog: CreateDialog,
    /// Whether the window had focus at the last update, once it has said.
    window_focused: Option<bool>,
    /// Whether a text field had focus when the native menu was last set.
    menu_text_focused: Option<bool>,
}

impl LauncherShell {
    fn on_ui_event(&mut self, event: &mut UIEvent, _cx: &mut ScriptCtx) {
        self.pending_events.push(event.clone());
    }

    fn bind_listeners(&self, cx: &mut ScriptCtx, canvas: Entity, root: Entity) {
        let options = UIListenerOptions {
            capture: true.into(),
            passive: true.into(),
            once: false.into(),
        };
        for &event_type in LAUNCHER_EVENTS {
            let listener = UIListener::method(cx, Self::on_ui_event);
            cx.ui_presentation(canvas)
                .add_event_listener(root, event_type, options, listener);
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
        let Some((document, root, focused)) = cx.resource::<UIPresentationSnapshot>().and_then(|snapshot| {
            self.keys.poll(&snapshot);
            self.menu.poll(&snapshot);
            self.create_dialog.poll(&snapshot);
            snapshot
                .documents()
                .iter()
                .find(|document| document.canvas == canvas)
                .map(|document| {
                    (
                        (document.document_instance, document.generation),
                        document.root,
                        document.focused,
                    )
                })
        }) else {
            if text_edited && let Some(mut commands) = cx.resource_mut::<UIPresentationCommands>() {
                commands.request_frame_after(std::time::Duration::ZERO);
            }
            return;
        };
        if self.document != Some(document) {
            self.bind_listeners(cx, canvas, root);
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
        let wizard_was_open = state.controller.wizard().open;
        for event in events {
            self.keys.follow(&mut state, &event);
            self.menu.follow(&event, &mut state);
            self.create_dialog.follow(&event);
            commands::dispatch(&mut state, &event);
        }
        let popup_request = self.menu.finish_batch(&mut state, native_results);
        if !wizard_was_open {
            self.keys.press(&mut state, &presses, focused);
        }
        let clipboard = state.clipboard.take();
        let create_open = state.controller.wizard().open;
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
            && !text_edited
        {
            return;
        }
        let Some(mut commands) = cx.resource_mut::<UIPresentationCommands>() else {
            return;
        };
        if self.document != Some(document) {
            self.collections.clear();
            self.keys.mount(&mut commands, document.0);
            self.menu.mount(&mut commands, document.0);
            self.create_dialog.mount(&mut commands, document.0);
        }
        if let Some(view) = view {
            view.publish(&mut commands, document.0, &mut self.collections);
        }
        if text_edited {
            commands.request_frame_after(std::time::Duration::ZERO);
        }
        self.keys.focus(&mut commands);
        self.menu.apply(&mut commands);
        self.create_dialog.apply(&mut commands, create_open);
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

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
