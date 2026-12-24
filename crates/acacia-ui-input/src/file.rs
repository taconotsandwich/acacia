//! The window's file dialog for a file input (HTML §4.10.5.1.18): asked for
//! once activating the input wants it, and its answer taken into the files
//! the input holds.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionModifiers, UIEventKey, UIPropertyId};
use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::ecs_dom::UIWorldViews;
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::systems::controls::file::{self, FileDialog};
use acacia_window::WindowFileDialogs;

use super::with_optional_resource;

/// Ask each window for the file dialog a canvas wants, and take the files
/// it answers with: `input` and `change` when they are not what the input
/// held, `cancel` when the user dismissed it or chose the same files. With
/// no host showing file dialogs, an activation asks for nothing.
pub(super) fn serve_dialogs(world: &mut World) {
    let pending: Vec<(Entity, Entity, FileDialog)> = {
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
    if !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    with_optional_resource::<WindowFileDialogs, _>(world, |world, mut dialogs| {
        with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, mut queue| {
            let mut stream = queue.as_deref_mut().map(UIActionSink::new);
            for (entity, input, dialog) in pending {
                UIDocumentStore::with_instance_mut(world, entity, |world, state| {
                    let Some(dialogs) = dialogs.as_deref_mut() else {
                        file::set_dialog(state, None);
                        return;
                    };
                    match dialog {
                        FileDialog::Wanted => {
                            let window = state.target_window;
                            let (multiple, extensions) = {
                                let views = UIWorldViews::new(world);
                                let view = views.tree(state);
                                (
                                    file::allows_multiple(view, input),
                                    file::accepted_extensions(view, input),
                                )
                            };
                            let opened = dialogs.open(window, multiple, extensions);
                            file::set_dialog(state, opened.map(|id| (input, FileDialog::Open(window, id))));
                        }
                        FileDialog::Open(window, id) => {
                            let Some(answer) = dialogs.take_result(window, id) else {
                                if !dialogs.is_open(window, id) {
                                    file::set_dialog(state, None);
                                }
                                return;
                            };
                            file::set_dialog(state, None);
                            // A dialog that could not be shown is one the user never
                            // chose from, so it answers as a dismissed one does.
                            let chosen = answer.result.ok().flatten();
                            if chosen.is_some_and(|paths| file::choose(world, state, input, paths)) {
                                for key in [
                                    UIEventKey::input(UIPropertyId::VALUE),
                                    UIEventKey::change(UIPropertyId::VALUE),
                                ] {
                                    file::push_value_event(
                                        world,
                                        stream.as_mut(),
                                        state,
                                        entity,
                                        input,
                                        key,
                                        UIActionModifiers::EMPTY,
                                    );
                                }
                            } else {
                                file::push_cancel(world, stream.as_mut(), state, entity, input);
                            }
                        }
                    }
                });
            }
        });
    });
}
