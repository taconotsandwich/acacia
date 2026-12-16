use acacia_input_core::InputProvider;
use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputPromptInfo};
use std::collections::BTreeSet;

use crate::mapping::Binding;
use crate::{ActionId, InputCompositePart, InputDeviceId, InputResource};

pub(super) fn detect_active_device_kind(input: &InputResource, active_scheme: Option<&str>) -> UIInputDeviceKind {
    if let Some(scheme) = active_scheme {
        let kind = device_kind_for_scheme(input, scheme);
        if kind != UIInputDeviceKind::Other {
            return kind;
        }
    }
    let state = input.primary();
    for dev in state.paired_devices() {
        if let Some(kind) = device_kind_for_device(input, dev) {
            return kind;
        }
    }
    for dev in input.providers.devices() {
        if let Some(kind) = device_kind_for_layout(input, &dev.layout) {
            return kind;
        }
    }
    UIInputDeviceKind::KeyboardMouse
}

pub(super) fn collect_prompt_snapshot(
    input: &InputResource,
) -> (Option<String>, UIInputDeviceKind, Vec<UIInputPromptInfo>) {
    let active_scheme = input.primary().active_scheme.clone();
    let active_device_kind = detect_active_device_kind(input, active_scheme.as_deref());

    let mut schemes = BTreeSet::<String>::new();
    for scheme in &input.action_maps.schemes {
        if !scheme.name.is_empty() {
            schemes.insert(scheme.name.clone());
        }
    }
    for map in input.action_maps.maps.values() {
        for list in map.bindings.values() {
            for binding in list {
                if !binding.scheme.is_empty() {
                    schemes.insert(binding.scheme.clone());
                }
            }
        }
    }

    let mut prompts = Vec::new();
    for map in input.action_maps.maps.values() {
        for def in map.actions.values() {
            let full_action = format!("{}/{}", map.name, def.name);
            let bindings = map.bindings.get(&def.action_id).map(Vec::as_slice).unwrap_or(&[]);
            if let Some(info) = resolve_prompt_entry(
                input,
                &full_action,
                def.action_id,
                bindings,
                active_scheme.as_deref(),
                None,
                active_device_kind,
            ) {
                prompts.push(info);
            }
            for scheme in &schemes {
                if let Some(info) = resolve_prompt_entry(
                    input,
                    &full_action,
                    def.action_id,
                    bindings,
                    active_scheme.as_deref(),
                    Some(scheme.as_str()),
                    active_device_kind,
                ) {
                    prompts.push(info);
                }
            }
        }
    }
    (active_scheme, active_device_kind, prompts)
}

fn resolve_prompt_entry(
    input: &InputResource,
    full_action: &str,
    action_id: ActionId,
    bindings: &[Binding],
    active_scheme: Option<&str>,
    requested_scheme: Option<&str>,
    active_device_kind: UIInputDeviceKind,
) -> Option<UIInputPromptInfo> {
    let target_scheme = requested_scheme.or(active_scheme);
    let selected_scheme = pick_binding_scheme(bindings, target_scheme)?;

    let (control_path, device) =
        resolve_slot_control(input, action_id, selected_scheme, target_scheme, active_device_kind);
    let device_kind = device
        .and_then(|id| device_kind_for_device(input, id))
        .or_else(|| {
            control_path
                .as_deref()
                .and_then(|p| p.split_once('/'))
                .and_then(|(layout, _)| device_kind_for_layout(input, layout))
        })
        .or_else(|| target_scheme.map(|s| device_kind_for_scheme(input, s)))
        .unwrap_or(active_device_kind);

    let (display_name, glyph_asset_id) = match (device, control_path.as_deref()) {
        (Some(dev), Some(path)) => (
            input
                .providers
                .display_name(dev, path)
                .map(|c| c.into_owned())
                .unwrap_or_else(|| fallback_control_name(path)),
            input.providers.glyph(dev, path).map(|id| *id.value().as_bytes()),
        ),
        (None, Some(path)) => (fallback_control_name(path), None),
        _ => (String::new(), None),
    };

    Some(UIInputPromptInfo {
        action: full_action.to_owned(),
        scheme: requested_scheme.map(str::to_owned),
        active_scheme: active_scheme.map(str::to_owned),
        device_id: device.map(|d| d.0),
        device_kind,
        control_path,
        display_name,
        glyph_asset_id,
    })
}

fn pick_binding_scheme<'a>(bindings: &'a [Binding], target_scheme: Option<&str>) -> Option<&'a str> {
    if bindings.is_empty() {
        return None;
    }
    if let Some(scheme) = target_scheme.filter(|s| !s.is_empty()) {
        if let Some(b) = bindings.iter().find(|b| b.scheme == scheme) {
            return Some(b.scheme.as_str());
        }
        if let Some(b) = bindings.iter().find(|b| b.scheme.is_empty()) {
            return Some(b.scheme.as_str());
        }
        return None;
    }
    if let Some(b) = bindings.iter().find(|b| b.scheme.is_empty()) {
        return Some(b.scheme.as_str());
    }
    Some(bindings[0].scheme.as_str())
}

fn slot_matches_target(
    input: &InputResource,
    control_path: &str,
    target_scheme: Option<&str>,
    active_device_kind: UIInputDeviceKind,
) -> bool {
    let Some((layout, _)) = control_path.split_once('/') else {
        return false;
    };
    if let Some(scheme_name) = target_scheme.filter(|s| !s.is_empty()) {
        if let Some(scheme) = input.action_maps.schemes.iter().find(|s| s.name == scheme_name) {
            return scheme.takes(input.layouts(), layout);
        }
        if let Some(layout_kind) = device_kind_for_layout(input, layout) {
            return layout_kind == device_kind_for_scheme(input, scheme_name);
        }
        return false;
    }
    device_kind_for_layout(input, layout) == Some(active_device_kind)
}

fn resolve_slot_control(
    input: &InputResource,
    action_id: ActionId,
    binding_scheme: &str,
    target_scheme: Option<&str>,
    active_device_kind: UIInputDeviceKind,
) -> (Option<String>, Option<InputDeviceId>) {
    let user = input.users.primary();
    let mut first: Option<(Option<String>, Option<InputDeviceId>)> = None;
    let mut index = 0_u32;
    while let Ok(slot) = input.binding_slot(user, action_id, binding_scheme, index, InputCompositePart::None) {
        index += 1;
        let path = input
            .binding_path(&slot)
            .ok()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mut device = input.binding_device(&slot).ok().flatten();
        if device.is_none()
            && let Some((layout, _)) = path.as_deref().and_then(|p| p.split_once('/'))
        {
            device = find_device_for_layout(input, layout);
        }
        if let Some(path_str) = path.as_deref()
            && slot_matches_target(input, path_str, target_scheme, active_device_kind)
        {
            return (path, device);
        }
        if first.is_none() {
            first = Some((path, device));
        }
    }
    first.unwrap_or((None, None))
}

fn find_device_for_layout(input: &InputResource, layout: &str) -> Option<InputDeviceId> {
    let primary = input.primary();
    for dev in primary.paired_devices() {
        if let Some(info) = input.providers.devices().iter().find(|d| d.id == dev)
            && input.layouts().is(&info.layout, layout)
        {
            return Some(dev);
        }
    }
    input
        .providers
        .devices()
        .iter()
        .find(|info| input.layouts().is(&info.layout, layout))
        .map(|info| info.id)
}

fn device_kind_for_device(input: &InputResource, dev: InputDeviceId) -> Option<UIInputDeviceKind> {
    if let Some(info) = input.providers.devices().iter().find(|d| d.id == dev)
        && let Some(kind) = device_kind_for_layout(input, &info.layout)
    {
        return Some(kind);
    }
    if let Some(phys) = input.physical.get(dev) {
        for layout in &phys.layouts {
            if let Some(kind) = device_kind_for_layout(input, layout) {
                return Some(kind);
            }
        }
    }
    None
}

fn device_kind_for_layout(input: &InputResource, layout: &str) -> Option<UIInputDeviceKind> {
    if input.layouts().is(layout, "Gamepad") {
        Some(UIInputDeviceKind::Gamepad)
    } else if input.layouts().is(layout, "Touch") {
        Some(UIInputDeviceKind::Touch)
    } else if input.layouts().is(layout, "Keyboard") || input.layouts().is(layout, "Mouse") {
        Some(UIInputDeviceKind::KeyboardMouse)
    } else {
        None
    }
}

fn device_kind_for_scheme(input: &InputResource, scheme_name: &str) -> UIInputDeviceKind {
    if let Some(scheme) = input.action_maps.schemes.iter().find(|s| s.name == scheme_name) {
        for req in &scheme.requires {
            if let Some(kind) = device_kind_for_layout(input, req) {
                return kind;
            }
        }
    }
    let lower = scheme_name.to_ascii_lowercase();
    if lower.contains("gamepad") || lower.contains("controller") {
        UIInputDeviceKind::Gamepad
    } else if lower.contains("touch") {
        UIInputDeviceKind::Touch
    } else if lower.contains("keyboard") || lower.contains("mouse") {
        UIInputDeviceKind::KeyboardMouse
    } else {
        UIInputDeviceKind::Other
    }
}

fn fallback_control_name(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((_, control)) if !control.is_empty() => control.to_owned(),
        _ => path.to_owned(),
    }
}
