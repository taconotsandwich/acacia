#![forbid(unsafe_code)]

use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_ui_api::UiDocumentInstanceId;
use acacia_ui_api::input_port::UiInputPort;
use acacia_ui_script::{UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};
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

#[script(access(
    resource_read(UiPresentationSnapshot, Windows, TextInputClaims),
    resource_write(
        LauncherState,
        UiPresentationCommands,
        UiInputPort,
        WindowInputFrames,
        WindowCommands,
        WindowMenus
    ),
    event_read(UiActionEvent)
))]
#[derive(Clone, Default)]
pub struct LauncherShell {
    document: Option<(UiDocumentInstanceId, u32)>,
    revision: u64,
    last_action: u64,
    collections: UiCollectionRows,
    keys: keys::Keys,
    menu: menu::Menu,
    /// Whether the window had focus at the last update, once it has said.
    window_focused: Option<bool>,
    /// Whether a text field had focus when the native menu was last set.
    menu_text_focused: Option<bool>,
}

impl Update for LauncherShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
        // A launcher field has the keyboard while the UI claims the window's
        // text input, which it does for as long as a text field has focus.
        let text_focused = cx
            .resource::<TextInputClaims>()
            .is_some_and(|claims| claims.get(PRIMARY_WINDOW_ID, TextInputOwner::Ui).is_some());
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
                pending_edits.push((PRIMARY_WINDOW_ID.0, command));
            } else if action == "settings" {
                open_settings = true;
            } else if action == "quit" {
                quit_requested = true;
            }
        }
        let text_edited = !pending_edits.is_empty();
        if text_edited && let Some(mut port) = cx.resource_mut::<UiInputPort>() {
            port.pending_text_edits.extend(pending_edits);
        }
        if quit_requested && let Some(mut window_commands) = cx.resource_mut::<WindowCommands>() {
            window_commands.close();
        }
        if open_settings && let Some(mut state) = cx.resource_mut::<LauncherState>() {
            commands::run(&mut state, "tab-settings", None);
        }

        let canvas = cx.entity();
        let Some((document, focused)) = cx.resource::<UiPresentationSnapshot>().and_then(|snapshot| {
            self.keys.poll(&snapshot);
            self.menu.poll(&snapshot);
            snapshot
                .documents()
                .iter()
                .find(|document| document.canvas == canvas)
                .map(|document| {
                    (
                        (document.document_instance, document.generation),
                        document.focused.get(),
                    )
                })
        }) else {
            if text_edited && let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() {
                commands.request_frame_after(std::time::Duration::ZERO);
            }
            return;
        };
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
        let events: Vec<_> = cx
            .events::<UiActionEvent>()
            .iter()
            .filter(|event| event.canvas == canvas && event.sequence() > self.last_action)
            .cloned()
            .collect();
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
        for event in events {
            self.last_action = event.sequence();
            self.keys.follow(&mut state, &event);
            self.menu.follow(&event, &mut state);
            commands::dispatch(&mut state, &event);
        }
        let popup_request = self.menu.finish_batch(&mut state, native_results);
        self.keys.press(&mut state, &presses, focused);
        let clipboard = state.clipboard.take();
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
        if view.is_none() && !self.keys.focusing() && !self.menu.changing() && !text_edited {
            return;
        }
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        if self.document != Some(document) {
            self.collections.clear();
            self.keys.mount(&mut commands, document.0);
            self.menu.mount(&mut commands, document.0);
        }
        if let Some(view) = view {
            view.publish(&mut commands, document.0, &mut self.collections);
        }
        if text_edited {
            commands.request_frame_after(std::time::Duration::ZERO);
        }
        self.keys.focus(&mut commands);
        self.menu.apply(&mut commands);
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
