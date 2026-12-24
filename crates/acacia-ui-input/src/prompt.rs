//! Synchronizes `<kbd acacia-input-action>` elements with resolved binding names
//! and device glyph assets from [`Input`]: the name is the prompt's text
//! and the glyph is an `<img>` child.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_input::Input;
use acacia_input::engine::InputState;
use acacia_input::ui_bridge::{ActionPromptInfo, InputDeviceKind};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_mount::ecs_dom::UIWorldViews;
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};

/// Update all mounted `<kbd acacia-input-action>` nodes directly from [`Input`].
pub fn ui_input_prompt_sync_system(world: &mut World) {
    world.resource_scope::<Input, _>(|world, input| {
        let state = InputState::of(&input);
        UIDocumentStore::for_each_instance_mut(world, |world, _entity, instance| {
            sync_canvas_prompts(world, instance, state);
        });
    });
}

/// Update `<kbd acacia-input-action>` nodes on a single already-checked-out
/// mounted instance when [`Input`] is present.
pub fn sync_instance_prompts(world: &mut World, state: &mut MountedUIInstance) {
    if !world.resources().contains::<Input>() {
        return;
    }
    world.resource_scope::<Input, _>(|world, input| {
        sync_canvas_prompts(world, state, InputState::of(&input));
    });
}

fn sync_canvas_prompts(world: &mut World, state: &mut MountedUIInstance, input: &InputState) {
    let prompts: Vec<(Entity, String, Option<String>)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        view.pre_order()
            .filter_map(|node| {
                if view.tag(node) != "kbd" {
                    return None;
                }
                let action = view.value(node, "acacia-input-action")?.trim().to_owned();
                let scheme = view
                    .value(node, "acacia-input-scheme")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                Some((node, action, scheme))
            })
            .collect()
    };

    for (node, action, scheme) in prompts {
        let resolved: Option<ActionPromptInfo> = (!action.is_empty())
            .then(|| input.resolve_action_prompt(&action, scheme.as_deref()))
            .flatten();

        let (display_name, control_path, device_kind, glyph_key) = match resolved {
            Some(info) => {
                let text = if !info.display_name.is_empty() {
                    info.display_name
                } else {
                    fallback_name(info.control_path.as_deref(), &action)
                };
                let glyph_key = info
                    .glyph_asset_id
                    .map(|bytes| uuid::Uuid::from_bytes(bytes).to_string());
                (
                    text,
                    info.control_path.unwrap_or_default(),
                    device_kind_slug(info.device_kind),
                    glyph_key,
                )
            }
            None => (
                fallback_name(None, &action),
                String::new(),
                device_kind_slug(input.active_device_kind()),
                None,
            ),
        };

        let glyph = glyph_key.as_deref().map(|key| (key, display_name.as_str()));
        let image_shown = state.sync_prompt_image(world, node, glyph);
        let text_value = (!image_shown && !display_name.is_empty()).then_some(display_name.as_str());
        if state.set_runtime_text_slot(world, node, text_value) {
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
        state.set_value_slot(world, node, "data-display-name", &display_name);
        state.set_value_slot(world, node, "data-control-path", &control_path);
        state.set_value_slot(world, node, "data-device-kind", device_kind);
        state.set_value_slot(world, node, "data-glyph", glyph_key.as_deref().unwrap_or(""));
    }
}

fn device_kind_slug(kind: InputDeviceKind) -> &'static str {
    match kind {
        InputDeviceKind::KeyboardMouse => "keyboard",
        InputDeviceKind::Gamepad => "gamepad",
        InputDeviceKind::Touch => "touch",
        InputDeviceKind::Other => "other",
    }
}

fn fallback_name(control_path: Option<&str>, action: &str) -> String {
    if let Some(path) = control_path.filter(|p| !p.is_empty()) {
        return path
            .rsplit_once('/')
            .map(|(_, c)| c)
            .filter(|c| !c.is_empty())
            .unwrap_or(path)
            .to_owned();
    }
    action
        .rsplit_once('/')
        .map(|(_, name)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or(action)
        .to_owned()
}
