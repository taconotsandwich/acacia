//! Synchronizes `<kbd acacia-input-action>` elements with resolved binding names
//! and device glyph assets from [`UiInputPort`].

use acacia_ecs::World;
use acacia_ui_api::input_port::{UiInputDeviceKind, UiInputPort, UiInputPromptInfo};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiImageSource;

use crate::mounted::{MountedUiInstance, UiDocumentStore};

/// Update all mounted `<kbd acacia-input-action>` nodes from the active [`UiInputPort`] snapshot.
pub fn ui_input_prompt_sync_system(world: &mut World) {
    let resources = world.resources();
    let Some(port) = resources.borrow::<UiInputPort>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        sync_canvas_prompts(state, &port);
    }
}

fn sync_canvas_prompts(state: &mut MountedUiInstance, port: &UiInputPort) {
    for idx in 0..state.node_count() {
        let node_idx = idx as u32;
        if state.dom().nodes[idx].tag != "kbd" || state.view().value(node_idx, "acacia-input-action").is_none() {
            continue;
        }
        let action = state
            .view()
            .value(node_idx, "acacia-input-action")
            .unwrap_or("")
            .trim()
            .to_owned();
        let scheme = state
            .view()
            .value(node_idx, "acacia-input-scheme")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let resolved: Option<&UiInputPromptInfo> = (!action.is_empty())
            .then(|| port.resolve_prompt(&action, scheme.as_deref()))
            .flatten();

        let (display_name, control_path, device_kind, glyph_uuid, image_source) = match resolved {
            Some(info) => {
                let text = if !info.display_name.is_empty() {
                    info.display_name.clone()
                } else {
                    fallback_name(info.control_path.as_deref(), &action)
                };
                let glyph_key = info
                    .glyph_asset_id
                    .map(|bytes| uuid::Uuid::from_bytes(bytes).to_string());
                let image = glyph_key.as_ref().map(|k| UiImageSource::Asset(k.clone()));
                (
                    text,
                    info.control_path.as_deref().unwrap_or("").to_owned(),
                    device_kind_slug(info.device_kind),
                    glyph_key.unwrap_or_default(),
                    image,
                )
            }
            None => (
                fallback_name(None, &action),
                String::new(),
                device_kind_slug(port.active_device_kind()),
                String::new(),
                None,
            ),
        };

        let text_value = (!display_name.is_empty()).then_some(display_name.as_str());
        if state.set_runtime_text_at(node_idx, text_value) {
            state.mark_dirty(node_idx, DirtyFlags::STYLE_DIRTY);
        }
        state.set_image_source_at(node_idx, image_source);
        state.set_value_at(node_idx, "data-display-name", &display_name);
        state.set_value_at(node_idx, "data-control-path", &control_path);
        state.set_value_at(node_idx, "data-device-kind", device_kind);
        state.set_value_at(node_idx, "data-glyph", &glyph_uuid);
    }
}

fn device_kind_slug(kind: UiInputDeviceKind) -> &'static str {
    match kind {
        UiInputDeviceKind::KeyboardMouse => "keyboard",
        UiInputDeviceKind::Gamepad => "gamepad",
        UiInputDeviceKind::Touch => "touch",
        UiInputDeviceKind::Other => "other",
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
