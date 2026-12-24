use acacia_input_core::InputProvider;

use super::{ActionPromptInfo, InputDeviceKind};
use crate::engine::InputState;
use crate::mapping::Binding;
use crate::{ActionId, InputCompositePart, InputDeviceId};

pub(super) fn detect_active_device_kind(input: &InputState, active_scheme: Option<&str>) -> InputDeviceKind {
    if let Some(scheme) = active_scheme {
        let kind = device_kind_for_scheme(input, scheme);
        if kind != InputDeviceKind::Other {
            return kind;
        }
    }
    let state = input.primary();
    let user = input.users.primary();
    if let Some(kind) = state
        .last_pressed_device
        .filter(|dev| input.users.eligible(user, *dev))
        .and_then(|dev| device_kind_for_device(input, dev))
    {
        return kind;
    }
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
    InputDeviceKind::KeyboardMouse
}

pub(super) fn resolve_action_prompt(
    input: &InputState,
    action: &str,
    scheme: Option<&str>,
) -> Option<ActionPromptInfo> {
    let requested = scheme.map(str::trim).filter(|s| !s.is_empty());
    let (map_name, action_name) = action.split_once('/')?;
    let map = input.action_maps.maps.get(map_name)?;
    let def = map.actions.get(action_name)?;
    let bindings = map.bindings.get(&def.action_id).map(Vec::as_slice).unwrap_or(&[]);
    let active_scheme = input.primary().active_scheme.as_deref();
    let active_device_kind = detect_active_device_kind(input, active_scheme);

    let canonical_requested = requested.map(|req| canonical_scheme_name(input, bindings, req));
    let target_scheme = canonical_requested.or(active_scheme);
    let selected_scheme = pick_binding_scheme(bindings, target_scheme)?;

    let (control_path, device) =
        resolve_slot_control(input, def.action_id, selected_scheme, target_scheme, active_device_kind);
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

    Some(ActionPromptInfo {
        action: action.to_owned(),
        scheme: canonical_requested.map(str::to_owned),
        active_scheme: active_scheme.map(str::to_owned),
        device_id: device.map(|d| d.0),
        device_kind,
        control_path,
        display_name,
        glyph_asset_id,
    })
}

fn canonical_scheme_name<'a>(input: &'a InputState, bindings: &'a [Binding], requested: &'a str) -> &'a str {
    if let Some(found) = input.action_maps.schemes.iter().find(|s| s.name == requested) {
        return found.name.as_str();
    }
    if let Some(found) = bindings.iter().find(|b| b.scheme == requested) {
        return found.scheme.as_str();
    }
    if let Some(found) = input
        .action_maps
        .schemes
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(requested))
    {
        return found.name.as_str();
    }
    if let Some(found) = bindings
        .iter()
        .find(|b| !b.scheme.is_empty() && b.scheme.eq_ignore_ascii_case(requested))
    {
        return found.scheme.as_str();
    }
    requested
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
    input: &InputState,
    control_path: &str,
    target_scheme: Option<&str>,
    active_device_kind: InputDeviceKind,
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
    input: &InputState,
    action_id: ActionId,
    binding_scheme: &str,
    target_scheme: Option<&str>,
    active_device_kind: InputDeviceKind,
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

fn find_device_for_layout(input: &InputState, layout: &str) -> Option<InputDeviceId> {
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

fn device_kind_for_device(input: &InputState, dev: InputDeviceId) -> Option<InputDeviceKind> {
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

fn device_kind_for_layout(input: &InputState, layout: &str) -> Option<InputDeviceKind> {
    if input.layouts().is(layout, "Gamepad") {
        Some(InputDeviceKind::Gamepad)
    } else if input.layouts().is(layout, "Touch") {
        Some(InputDeviceKind::Touch)
    } else if input.layouts().is(layout, "Keyboard") || input.layouts().is(layout, "Mouse") {
        Some(InputDeviceKind::KeyboardMouse)
    } else {
        None
    }
}

fn device_kind_for_scheme(input: &InputState, scheme_name: &str) -> InputDeviceKind {
    if let Some(scheme) = input.action_maps.schemes.iter().find(|s| s.name == scheme_name) {
        for req in &scheme.requires {
            if let Some(kind) = device_kind_for_layout(input, req) {
                return kind;
            }
        }
    }
    let lower = scheme_name.to_ascii_lowercase();
    if lower.contains("gamepad") || lower.contains("controller") {
        InputDeviceKind::Gamepad
    } else if lower.contains("touch") {
        InputDeviceKind::Touch
    } else if lower.contains("keyboard") || lower.contains("mouse") {
        InputDeviceKind::KeyboardMouse
    } else {
        InputDeviceKind::Other
    }
}

fn fallback_control_name(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((_, control)) if !control.is_empty() => control.to_owned(),
        _ => path.to_owned(),
    }
}
