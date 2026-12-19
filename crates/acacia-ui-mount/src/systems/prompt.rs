//! Synchronizes `<kbd acacia-input-action>` elements with resolved binding names
//! and device glyph assets from [`UIInputPort`]: the name is the prompt's text
//! and the glyph is an `<img>` child.

use acacia_ecs::World;
use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputPort, UIInputPromptInfo};
use acacia_ui_layout::DirtyFlags;

use crate::mounted::{MountedUIInstance, UIDocumentStore};

/// Update all mounted `<kbd acacia-input-action>` nodes from the active [`UIInputPort`] snapshot.
pub fn ui_input_prompt_sync_system(world: &mut World) {
    let resources = world.resources();
    let Some(port) = resources.borrow::<UIInputPort>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        sync_canvas_prompts(state, &port);
    }
}

fn sync_canvas_prompts(state: &mut MountedUIInstance, port: &UIInputPort) {
    state.for_each_live_node_mut(|mut live| {
        let node_idx = live.index();
        let (action, scheme) = {
            let view = live.view();
            if live.node().tag != "kbd" {
                return;
            }
            let Some(raw_action) = view.value(node_idx, "acacia-input-action") else {
                return;
            };
            let action = raw_action.trim().to_owned();
            let scheme = view
                .value(node_idx, "acacia-input-scheme")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            (action, scheme)
        };
        let resolved: Option<&UIInputPromptInfo> = (!action.is_empty())
            .then(|| port.resolve_prompt(&action, scheme.as_deref()))
            .flatten();

        let (display_name, control_path, device_kind, glyph_key) = match resolved {
            Some(info) => {
                let text = if !info.display_name.is_empty() {
                    info.display_name.clone()
                } else {
                    fallback_name(info.control_path.as_deref(), &action)
                };
                let glyph_key = info
                    .glyph_asset_id
                    .map(|bytes| uuid::Uuid::from_bytes(bytes).to_string());
                (
                    text,
                    info.control_path.as_deref().unwrap_or("").to_owned(),
                    device_kind_slug(info.device_kind),
                    glyph_key,
                )
            }
            None => (
                fallback_name(None, &action),
                String::new(),
                device_kind_slug(port.active_device_kind()),
                None,
            ),
        };

        let glyph = glyph_key.as_deref().map(|key| (key, display_name.as_str()));
        let image_shown = live.set_prompt_glyph(glyph);
        let text_value = (!image_shown && !display_name.is_empty()).then_some(display_name.as_str());
        if live.set_runtime_text(text_value) {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
        live.set_value("data-display-name", &display_name);
        live.set_value("data-control-path", &control_path);
        live.set_value("data-device-kind", device_kind);
        live.set_value("data-glyph", glyph_key.as_deref().unwrap_or(""));
    });
}

fn device_kind_slug(kind: UIInputDeviceKind) -> &'static str {
    match kind {
        UIInputDeviceKind::KeyboardMouse => "keyboard",
        UIInputDeviceKind::Gamepad => "gamepad",
        UIInputDeviceKind::Touch => "touch",
        UIInputDeviceKind::Other => "other",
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
