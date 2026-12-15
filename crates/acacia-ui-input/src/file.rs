//! The window's file dialog for a file input (HTML §4.10.5.1.18): asked for
//! once activating the input wants it, and its answer taken into the files
//! the input holds.

use acacia_ecs::World;
use acacia_ui_api::{UiActionModifiers, UiEventKey, UiPropertyId};
use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::systems::controls::file::{self, FileDialog};
use acacia_window::WindowFileDialogs;

/// Ask each window for the file dialog a canvas wants, and take the files
/// it answers with: `input` and `change` when they are not what the input
/// held, `cancel` when the user dismissed it or chose the same files. With
/// no host showing file dialogs, an activation asks for nothing.
pub(super) fn serve_dialogs(world: &World) {
    let pending: Vec<(acacia_core::Entity, u32, FileDialog)> = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        store
            .iter()
            .filter_map(|(&entity, state)| file::dialog(state).map(|(input, dialog)| (entity, input, dialog)))
            .collect()
    };
    if pending.is_empty() {
        return;
    }
    let resources = world.resources();
    let mut dialogs = resources.borrow_mut::<WindowFileDialogs>();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    for (entity, input, dialog) in pending {
        let Some(state) = store.get_mut(entity) else {
            continue;
        };
        let Some(dialogs) = dialogs.as_deref_mut() else {
            file::set_dialog(state, None);
            continue;
        };
        match dialog {
            FileDialog::Wanted => {
                let window = state.target_window;
                let view = state.view();
                let opened = dialogs.open(
                    window,
                    file::allows_multiple(view, input),
                    file::accepted_extensions(view, input),
                );
                file::set_dialog(state, opened.map(|id| (input, FileDialog::Open(window, id))));
            }
            FileDialog::Open(window, id) => {
                let Some(answer) = dialogs.take_result(window, id) else {
                    if !dialogs.is_open(window, id) {
                        file::set_dialog(state, None);
                    }
                    continue;
                };
                file::set_dialog(state, None);
                // A dialog that could not be shown is one the user never
                // chose from, so it answers as a dismissed one does.
                let chosen = answer.result.ok().flatten();
                if chosen.is_some_and(|paths| file::choose(state, input, paths)) {
                    for key in [
                        UiEventKey::input(UiPropertyId::VALUE),
                        UiEventKey::change(UiPropertyId::VALUE),
                    ] {
                        file::push_value_event(stream.as_mut(), state, entity, input, key, UiActionModifiers::EMPTY);
                    }
                } else {
                    file::push_cancel(stream.as_mut(), state, entity, input);
                }
            }
        }
    }
}
