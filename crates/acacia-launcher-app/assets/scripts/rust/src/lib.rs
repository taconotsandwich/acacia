#![forbid(unsafe_code)]

use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_ui_api::UiDocumentInstanceId;
use acacia_ui_script::{UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};

mod commands;
pub mod state;
mod view;
use state::LauncherState;

#[script(access(
    resource_read(UiPresentationSnapshot),
    resource_write(LauncherState, UiPresentationCommands),
    event_read(UiActionEvent)
))]
#[derive(Clone, Default)]
pub struct LauncherShell {
    document: Option<(UiDocumentInstanceId, u32)>,
    revision: u64,
    last_action: u64,
    collections: UiCollectionRows,
}

impl Update for LauncherShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let canvas = cx.entity();
        let document = cx.resource::<UiPresentationSnapshot>().and_then(|snapshot| {
            snapshot
                .documents()
                .iter()
                .find(|document| document.canvas == canvas)
                .map(|document| (document.document_instance, document.generation))
        });
        let Some(document) = document else {
            return;
        };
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
        for event in events {
            self.last_action = event.sequence();
            commands::dispatch(&mut state, &event);
        }
        if self.document == Some(document) && self.revision == state.revision {
            return;
        }
        let view = view::View::from_state(&state);
        self.revision = state.revision;
        drop(state);
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        if self.document != Some(document) {
            self.collections.clear();
        }
        view.publish(&mut commands, document.0, &mut self.collections);
        self.document = Some(document);
    }
}
