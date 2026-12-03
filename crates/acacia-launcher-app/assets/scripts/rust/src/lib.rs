#![forbid(unsafe_code)]

use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_ui_api::UiDocumentInstanceId;
use acacia_ui_script::{UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowInputFrames, WindowMenus, Windows};

mod commands;
mod keys;
mod menu;
pub mod state;
mod view;
use menu::PopupRequest;
use state::LauncherState;

#[script(access(
    resource_read(UiPresentationSnapshot, Windows),
    resource_write(
        LauncherState,
        UiPresentationCommands,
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
}

impl Update for LauncherShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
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
        let native_results = cx
            .resource_mut::<WindowMenus>()
            .map(|mut menus| menus.take_context_results(PRIMARY_WINDOW_ID))
            .unwrap_or_default();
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
        if view.is_none() && !self.keys.focusing() && !self.menu.changing() {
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
