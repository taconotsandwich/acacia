use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_ui_api::motion::{UiAnimTarget, UiPropertyError};
use acacia_ui_api::{UiElementId, UiPropertyId};
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::{ComputedStyle, UiDamage, descriptor};
use acacia_value::Value;
use glam::Vec4;

use super::UI_PROPERTY_BACKEND;
use crate::mounted::{MountedNode, MountedUiInstance, UiDocumentStore};

pub(super) fn apply_property_damage(state: &mut MountedUiInstance, node_idx: u32, damage: UiDamage) {
    let flags = DirtyFlags::from(damage);
    if flags.is_empty() {
        return;
    }
    let layout_update = {
        let Some(mut live) = state.live_node_mut(node_idx) else {
            return;
        };
        live.mark_local(flags);
        if flags.contains(DirtyFlags::LAYOUT_DIRTY) {
            live.mark_local(DirtyFlags::PAINT_DIRTY);
            let taffy_style = computed_to_taffy(live.style());
            Some((taffy_style, live.state().taffy_node))
        } else {
            None
        }
    };
    if let Some((taffy_style, taffy_node)) = layout_update {
        state.inline_layout.invalidate_inputs(node_idx);
        if let Some(taffy_id) = taffy_node {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }
    }
}

pub(super) fn is_author_important(state: &MountedUiInstance, node_idx: u32, target: &UiAnimTarget) -> bool {
    let media = state.last_style_environment.unwrap_or_default();
    let view = state.view();
    let containers = crate::containers::Containers::stored(view);
    acacia_ui_style::has_important_author_declaration(
        &view,
        node_idx,
        &state.stylesheets,
        acacia_ui_style::StyleContext {
            media,
            containers: &containers,
        },
        target.longhand(),
        target.material_property(),
    )
}

pub(super) fn restore_cascaded_longhand(state: &mut MountedUiInstance, node_idx: u32, property: UiPropertyId) {
    let Some(row) = descriptor(property) else {
        return;
    };
    let resolved = {
        let view = state.view();
        let Some(live) = view.live_node(node_idx) else {
            return;
        };
        let parent_style = live.parent().and_then(|pi| view.live_node(pi)).map(|p| p.style());
        let media = state.last_style_environment.unwrap_or_default();
        let containers = crate::containers::Containers::stored(view);
        acacia_ui_style::StyleResolver::resolve(
            &view,
            node_idx,
            parent_style,
            &state.stylesheets,
            acacia_ui_style::StyleContext {
                media,
                containers: &containers,
            },
        )
    };
    let changed = {
        let Some(mut live) = state.live_node_mut(node_idx) else {
            return;
        };
        let changed = row.changed(live.style(), &resolved);
        if let Some(decl) = row.computed_declaration(&resolved) {
            row.apply(&mut live.state_mut().computed_style, &decl);
        }
        changed
    };
    if changed {
        apply_property_damage(state, node_idx, row.damage());
    }
}

pub(super) fn clamp_layer_scalar(name: &str, v: f32) -> f32 {
    match name {
        "opacity" | "-acacia-hit-test-alpha" => v.clamp(0.0, 1.0),
        "font-weight" => v.clamp(1.0, 1000.0),
        "aspect-ratio" => v.max(f32::MIN_POSITIVE),
        "width"
        | "height"
        | "min-width"
        | "max-width"
        | "min-height"
        | "max-height"
        | "flex-grow"
        | "flex-shrink"
        | "flex-basis"
        | "row-gap"
        | "column-gap"
        | "padding-top"
        | "padding-right"
        | "padding-bottom"
        | "padding-left"
        | "border-top-width"
        | "border-right-width"
        | "border-bottom-width"
        | "border-left-width"
        | "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-left-radius"
        | "border-bottom-right-radius"
        | "font-size"
        | "line-height"
        | "text-decoration-thickness"
        | "-webkit-text-stroke-width"
        | "outline-width"
        | "perspective" => v.max(0.0),
        _ => v,
    }
}

pub(super) fn normalize_layer_value(target: &UiAnimTarget, value: Value) -> Result<Value, UiPropertyError> {
    match target {
        UiAnimTarget::MaterialProperty(_) => Ok(match value {
            Value::Color(c) => Value::Color(Color::new(
                c.r.clamp(0.0, 1.0),
                c.g.clamp(0.0, 1.0),
                c.b.clamp(0.0, 1.0),
                c.a.clamp(0.0, 1.0),
            )),
            other => other,
        }),
        UiAnimTarget::Longhand(property) => {
            let Some(row) = descriptor(*property) else {
                return Err(UiPropertyError::UnsupportedProperty);
            };
            Ok(match value {
                Value::Color(Color { r, g, b, a }) => Value::Vec4(Vec4::new(
                    r.clamp(0.0, 1.0),
                    g.clamp(0.0, 1.0),
                    b.clamp(0.0, 1.0),
                    a.clamp(0.0, 1.0),
                )),
                Value::Float(v) => Value::from_f32(clamp_layer_scalar(row.name(), v as f32)),
                Value::Length(mut len) => {
                    len.value = clamp_layer_scalar(row.name(), len.value);
                    Value::Length(len)
                }
                other => other,
            })
        }
    }
}

pub(super) fn apply_target_value(
    style: &mut ComputedStyle,
    target: &UiAnimTarget,
    value: &Value,
) -> Result<UiDamage, UiPropertyError> {
    match target {
        UiAnimTarget::MaterialProperty(name) => {
            style.material_properties.insert_in_place(name, value.clone());
            Ok(UiDamage::PAINT)
        }
        UiAnimTarget::Longhand(property) => {
            let Some(row) = descriptor(*property) else {
                return Err(UiPropertyError::UnsupportedProperty);
            };
            row.set_keyframe_value(style, value);
            Ok(row.damage())
        }
    }
}

/// Re-apply active timeline overrides onto `computed` after CSS and script layers resolve.
pub fn reapply_timeline_overrides(node: &MountedNode, computed: &mut ComputedStyle) {
    for entry in &node.timeline_overrides {
        if entry.count > 0
            && let Some(value) = &entry.value
        {
            let _ = apply_target_value(computed, &entry.target, value);
        }
    }
}

/// Resolve `"-acacia-material-<name>"` or a canonical CSS longhand name into a [`UiAnimTarget`].
pub fn resolve_anim_target(property: &str) -> Option<UiAnimTarget> {
    if let Some(parameter) = property.strip_prefix("-acacia-material-") {
        let parameter = parameter.trim();
        return (!parameter.is_empty()).then(|| UiAnimTarget::MaterialProperty(parameter.to_owned()));
    }
    let id = acacia_ui_style::longhand_id(property)?;
    let row = descriptor(id)?;
    if row.value_kinds().is_empty() {
        return None;
    }
    Some(UiAnimTarget::Longhand(id))
}

/// Resolve an authored element selector (`#id`, CSS selector, or bare `acacia-id`) on `canvas`.
pub fn resolve_element_selector(world: &World, canvas: Entity, selector: &str) -> Option<UiElementId> {
    let selector = selector.trim();
    if selector.is_empty() {
        return None;
    }
    let store = world.get_resource::<UiDocumentStore>()?;
    let state = store.get(canvas)?;
    if let Some(idx) = state.dom().query_selector(selector) {
        return Some(state.identify(idx));
    }
    let idx = state
        .live_nodes()
        .find(|live| live.node().is_element() && live.node().local_id.as_deref() == Some(selector))?
        .index();
    Some(state.identify(idx))
}

/// Acquire or release a timeline layer override through the active UI motion/property ports.
pub fn set_timeline_override(
    world: &mut World,
    canvas: Entity,
    element: UiElementId,
    target: &UiAnimTarget,
    active: bool,
) {
    if let Some(host) = world
        .get_resource::<acacia_ui_api::motion::UiMotionPort>()
        .map(|port| port.host())
    {
        host.set_timeline_override(world, canvas, element, target, active);
        return;
    }
    let backend = world
        .get_resource::<acacia_ui_api::motion::UiPropertyPort>()
        .map(|port| port.backend())
        .unwrap_or(&UI_PROPERTY_BACKEND);
    backend.set_timeline_override(world, canvas, element, target, active);
}

/// Write a timeline sample from packed FFI scalar components through the unified UI property layer.
pub fn write_timeline_layer_components(
    world: &mut World,
    canvas: Entity,
    element: UiElementId,
    target: &UiAnimTarget,
    value_kind: u8,
    components: [f32; 4],
) -> Result<(), UiPropertyError> {
    if !components.into_iter().all(f32::is_finite) {
        return Err(UiPropertyError::BindingInvalidated);
    }
    let value = match value_kind {
        0 => Value::Float(f64::from(components[0])),
        1 => Value::Vec2(glam::Vec2::new(components[0], components[1])),
        2 => Value::Vec3(glam::Vec3::new(components[0], components[1], components[2])),
        3 => Value::Vec4(Vec4::new(components[0], components[1], components[2], components[3])),
        4 => Value::Color(Color::new(components[0], components[1], components[2], components[3])),
        _ => return Err(UiPropertyError::UnsupportedProperty),
    };
    let backend = world
        .get_resource::<acacia_ui_api::motion::UiPropertyPort>()
        .map(|port| port.backend())
        .unwrap_or(&UI_PROPERTY_BACKEND);
    backend.write_layer_value(world, canvas, element, target, value, true)
}
