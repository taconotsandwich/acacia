use acacia_ecs::{Phase, World};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_input::{Input, InputProvider, engine::InputState};

#[derive(Default)]
struct SentLabels(Option<Vec<(String, String)>>);
impl acacia_core::Resource for SentLabels {}

/// Install after input polling and before UI scripts submit Play commands.
pub fn install(app: &mut acacia_app::App) {
    app.add_resource(SentLabels::default());
    app.schedule
        .add_exclusive_system_to_set(Phase::EarlyUpdate, "editor_key_labels", sync);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "input_poll", "editor_key_labels");
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "editor_key_labels", "script_network_pump");
}

fn sync(world: &mut World) {
    let labels = {
        let Some(input) = world.get_resource::<Input>() else {
            return;
        };
        let input = InputState::of(&input);
        let Some(keyboard) = input
            .providers
            .devices()
            .iter()
            .find(|device| input.layouts().is(&device.layout, "Keyboard"))
        else {
            return;
        };
        acacia_input::raw::KEY_NAMES
            .iter()
            .filter_map(|key| {
                input
                    .providers
                    .display_name(keyboard.id, &format!("Keyboard/{key}"))
                    .map(|label| ((*key).to_owned(), label.into_owned()))
            })
            .collect::<Vec<_>>()
    };
    if world.resource::<SentLabels>().0.as_ref() == Some(&labels) {
        return;
    }
    let Some(handle) = world.get_resource::<SessionHandle>() else {
        return;
    };
    if handle.set_play_key_labels(labels.clone()) {
        drop(handle);
        world.resource_mut::<SentLabels>().0 = Some(labels);
    }
}

#[cfg(test)]
#[path = "tests/play_key_labels.rs"]
mod tests;
