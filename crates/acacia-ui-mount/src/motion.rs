mod values;

use std::any::Any;

use acacia_core::{ClockId, Color, Entity};
use acacia_ecs::World;
use acacia_ui_api::action::UiEventKey;
use acacia_ui_api::motion::{
    UiAnimTarget, UiCssPropertyWrite, UiPropertyBackend, UiPropertyError, UiPropertyPort, UiPropertySnapshot,
    UiPropertyValueShape, UiReservationToken,
};
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiElementId, UiPropertyId};
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::{UiDamage, descriptor};
use acacia_value::{Value, ValueShape};
use glam::Vec4;

use crate::action_events::{UiActionSink, UiActionSource};
use crate::canvas::UICanvas;
use crate::mounted::{
    MountedUiInstance, UiDocumentStore, UiMaterialReservation, UiMaterialSnapshot, UiStyleReservation, UiStyleSnapshot,
};

pub static UI_PROPERTY_BACKEND: MountUiPropertyBackend = MountUiPropertyBackend;

pub struct MountUiPropertyBackend;

/// Register [`UI_PROPERTY_BACKEND`] as the world's [`UiPropertyPort`] if absent.
pub fn ensure_property_port(world: &mut World) {
    if !world.resources().contains::<UiPropertyPort>() {
        world.insert_resource(UiPropertyPort::new(&UI_PROPERTY_BACKEND));
    }
}

#[derive(Debug)]
struct MountReservation(UiStyleReservation);

impl UiReservationToken for MountReservation {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug)]
struct MountMaterialReservation(UiMaterialReservation);

impl UiReservationToken for MountMaterialReservation {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug)]
struct MountSnapshot {
    property: UiPropertyId,
    snapshot: UiStyleSnapshot,
}

impl UiPropertySnapshot for MountSnapshot {
    fn property(&self) -> UiPropertyId {
        self.property
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug)]
struct MountMaterialSnapshot {
    snapshot: UiMaterialSnapshot,
}

impl UiPropertySnapshot for MountMaterialSnapshot {
    fn property(&self) -> UiPropertyId {
        UiPropertyId::new(0)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn validate_canvas_element<'a>(
    world: &'a World,
    canvas: Entity,
    element: UiElementId,
) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, UiPropertyError> {
    if !world.is_alive(canvas) {
        return Err(UiPropertyError::TargetDestroyed);
    }
    if world.get_component::<UICanvas>(canvas).is_none() {
        return Err(UiPropertyError::BindingInvalidated);
    }
    let store = world
        .get_resource::<UiDocumentStore>()
        .ok_or(UiPropertyError::BindingInvalidated)?;
    let state = store.get(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
    state.resolve(element).map_err(|_| UiPropertyError::TargetDestroyed)?;
    Ok(store)
}

fn validate_store<'a>(
    world: &'a World,
    canvas: Entity,
    element: UiElementId,
    property: UiPropertyId,
    reservation: Option<&dyn UiReservationToken>,
) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, UiPropertyError> {
    let store = validate_canvas_element(world, canvas, element)?;
    if let Some(reservation) = reservation {
        let Some(state) = store.get(canvas) else {
            return Err(UiPropertyError::TargetDestroyed);
        };
        let Some(mount_res) = reservation.as_any().downcast_ref::<MountReservation>() else {
            return Err(UiPropertyError::BindingInvalidated);
        };
        if !state.style_reservation_is_current(element, property, &mount_res.0) {
            return Err(UiPropertyError::BindingInvalidated);
        }
    }
    Ok(store)
}

fn validate_material_store<'a>(
    world: &'a World,
    canvas: Entity,
    element: UiElementId,
    parameter: &str,
    reservation: Option<&dyn UiReservationToken>,
) -> Result<acacia_ecs::Borrow<'a, UiDocumentStore>, UiPropertyError> {
    let store = validate_canvas_element(world, canvas, element)?;
    if let Some(reservation) = reservation {
        let Some(state) = store.get(canvas) else {
            return Err(UiPropertyError::TargetDestroyed);
        };
        let Some(mount_res) = reservation.as_any().downcast_ref::<MountMaterialReservation>() else {
            return Err(UiPropertyError::BindingInvalidated);
        };
        if !state.material_reservation_is_current(element, parameter, &mount_res.0) {
            return Err(UiPropertyError::BindingInvalidated);
        }
    }
    Ok(store)
}

fn apply_property_damage(state: &mut MountedUiInstance, node_idx: u32, damage: UiDamage) {
    let flags = DirtyFlags::from(damage);
    if flags.is_empty() {
        return;
    }
    state.nodes[node_idx as usize].mark(flags);
    if flags.contains(DirtyFlags::LAYOUT_DIRTY) {
        state.inline_layout.invalidate_inputs(node_idx);
        state.nodes[node_idx as usize].mark(DirtyFlags::PAINT_DIRTY);
        let taffy_style = computed_to_taffy(&state.nodes[node_idx as usize].computed_style);
        if let Some(taffy_id) = state.nodes[node_idx as usize].taffy_node {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }
    }
}

fn target_suppressed(node: &crate::mounted::MountedNode, target: &UiAnimTarget) -> bool {
    match target {
        UiAnimTarget::Longhand(id) => node.immediate_styles.contains(id),
        UiAnimTarget::MaterialProperty(name) => node.holds_material_property(name),
    }
}

impl UiPropertyBackend for MountUiPropertyBackend {
    fn validate(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
        reservation: Option<&dyn UiReservationToken>,
    ) -> Result<(), UiPropertyError> {
        validate_store(world, canvas, element, property, reservation).map(|_| ())
    }

    fn reserve(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Result<Box<dyn UiReservationToken>, UiPropertyError> {
        drop(validate_store(world, canvas, element, property, None)?);
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        let lease = state
            .reserve_style(element, property)
            .map_err(|_| UiPropertyError::BindingInvalidated)?;
        Ok(Box::new(MountReservation(lease)))
    }

    fn resolve_shape(
        &self,
        property: UiPropertyId,
        shape: ValueShape,
    ) -> Result<UiPropertyValueShape, UiPropertyError> {
        values::resolve_shape(property, shape)
    }

    fn accepts(&self, property: UiPropertyId, shape: UiPropertyValueShape, value: Value) -> bool {
        (!matches!(value, Value::Vec4(v) if v.min_element() < 0. || v.max_element() > 1.))
            && values::declaration(shape, property, value).is_some()
    }

    fn read_value(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
        shape: UiPropertyValueShape,
    ) -> Result<Option<Value>, UiPropertyError> {
        let store = validate_store(world, canvas, element, property, None)?;
        let state = store.get(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        let metrics = world.get_resource::<acacia_ui_paint::UiImageMetrics>();
        Ok(values::read(shape, state, element, property, metrics.as_deref()).and_then(values::validated_value))
    }

    fn write_script_value(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
        shape: UiPropertyValueShape,
        value: Value,
    ) -> Result<(), UiPropertyError> {
        drop(validate_store(world, canvas, element, property, None)?);
        let parsed = values::sampled_declaration(shape, property, value).ok_or(UiPropertyError::BindingInvalidated)?;
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        state
            .write_parsed_style_now(element, parsed)
            .map(|_| ())
            .map_err(|_| UiPropertyError::BindingInvalidated)
    }

    fn capture_snapshot(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
    ) -> Option<Box<dyn UiPropertySnapshot>> {
        let store = world.get_resource::<UiDocumentStore>()?;
        let snapshot = store.get(canvas)?.capture_style(element, property).ok()?;
        Some(Box::new(MountSnapshot { property, snapshot }))
    }

    fn refresh_snapshot(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        property: UiPropertyId,
        snapshot: &mut dyn UiPropertySnapshot,
    ) {
        let Some(store) = world.get_resource::<UiDocumentStore>() else {
            return;
        };
        let Some(state) = store.get(canvas) else {
            return;
        };
        let Ok(fresh) = state.capture_style(element, property) else {
            return;
        };
        if let Some(saved) = snapshot.as_any_mut().downcast_mut::<MountSnapshot>() {
            saved.snapshot = fresh;
        }
    }

    fn restore_snapshot(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        snapshot: &dyn UiPropertySnapshot,
    ) -> Result<(), UiPropertyError> {
        drop(validate_store(world, canvas, element, snapshot.property(), None)?);
        let Some(saved) = snapshot.as_any().downcast_ref::<MountSnapshot>() else {
            return Err(UiPropertyError::BindingInvalidated);
        };
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        state
            .restore_style(element, &saved.snapshot)
            .map(|_| ())
            .map_err(|_| UiPropertyError::BindingInvalidated)
    }

    fn material_resolve(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
        shape: ValueShape,
    ) -> Result<bool, UiPropertyError> {
        if parameter.trim().is_empty()
            || !matches!(
                shape,
                ValueShape::Float | ValueShape::Vec2 | ValueShape::Vec3 | ValueShape::Vec4 | ValueShape::Color
            )
        {
            return Err(UiPropertyError::UnsupportedProperty);
        }
        let store = validate_canvas_element(world, canvas, element)?;
        let state = store.get(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        let index = state.resolve(element).map_err(|_| UiPropertyError::TargetDestroyed)?;
        let current = state
            .material_property_in_world(index, world, parameter)
            .ok_or(UiPropertyError::BindingInvalidated)?;
        match (shape, &current) {
            (ValueShape::Float, Value::Float(_))
            | (ValueShape::Vec2, Value::Vec2(_))
            | (ValueShape::Vec3, Value::Vec3(_))
            | (ValueShape::Vec4, Value::Vec4(_))
            | (ValueShape::Color, Value::Vec4(_)) => Ok(false),
            (ValueShape::Vec4, Value::Color(_)) | (ValueShape::Color, Value::Color(_)) => Ok(true),
            _ => Err(UiPropertyError::UnsupportedProperty),
        }
    }

    fn material_validate(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
        reservation: Option<&dyn UiReservationToken>,
    ) -> Result<(), UiPropertyError> {
        validate_material_store(world, canvas, element, parameter, reservation).map(|_| ())
    }

    fn material_reserve(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
    ) -> Result<Box<dyn UiReservationToken>, UiPropertyError> {
        drop(validate_material_store(world, canvas, element, parameter, None)?);
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        let lease = state
            .reserve_material_property(element, parameter)
            .map_err(|_| UiPropertyError::BindingInvalidated)?;
        Ok(Box::new(MountMaterialReservation(lease)))
    }

    fn material_read(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
        shape: ValueShape,
        preview_active: bool,
    ) -> Result<Value, UiPropertyError> {
        let store = validate_material_store(world, canvas, element, parameter, None)?;
        let state = store.get(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        let index = state.resolve(element).map_err(|_| UiPropertyError::TargetDestroyed)?;
        let current = state
            .material_property_in_world(index, world, parameter)
            .or_else(|| preview_active.then(|| Value::default_for(shape)))
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let converted = match (shape, current) {
            (ValueShape::Float, Value::Float(v)) => Value::Float(v),
            (ValueShape::Vec2, Value::Vec2(v)) => Value::Vec2(v),
            (ValueShape::Vec3, Value::Vec3(v)) => Value::Vec3(v),
            (ValueShape::Vec4, Value::Vec4(v)) => Value::Vec4(v),
            (ValueShape::Vec4, Value::Color(c)) => {
                Value::Vec4(acacia_ui_paint::srgb_to_linear([c.r, c.g, c.b, c.a]).into())
            }
            (ValueShape::Color, Value::Color(c)) => Value::Color(c),
            (ValueShape::Color, Value::Vec4(v)) => Value::Color(Color::new(v.x, v.y, v.z, v.w)),
            _ => return Err(UiPropertyError::BindingInvalidated),
        };
        values::validated_value(converted).ok_or(UiPropertyError::BindingInvalidated)
    }

    fn material_write(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
        shape: ValueShape,
        stored_is_color: bool,
        value: Value,
    ) -> Result<(), UiPropertyError> {
        drop(validate_material_store(world, canvas, element, parameter, None)?);
        let written = match (stored_is_color, values::validated_value(value)) {
            (true, Some(Value::Vec4(v))) => {
                let srgb = acacia_ui_paint::linear_to_srgb(v.clamp(Vec4::ZERO, Vec4::ONE).to_array());
                Value::Color(Color::new(srgb[0], srgb[1], srgb[2], srgb[3]))
            }
            (false, Some(Value::Color(c))) => Value::Vec4(Vec4::new(c.r, c.g, c.b, c.a)),
            (_, Some(v)) if v.shape() == shape => v,
            _ => return Err(UiPropertyError::BindingInvalidated),
        };
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        state
            .write_material_property_now(element, parameter, written)
            .map(|_| ())
            .map_err(|_| UiPropertyError::BindingInvalidated)
    }

    fn material_capture_snapshot(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
    ) -> Option<Box<dyn UiPropertySnapshot>> {
        let store = world.get_resource::<UiDocumentStore>()?;
        let snapshot = store.get(canvas)?.capture_material_property(element, parameter).ok()?;
        Some(Box::new(MountMaterialSnapshot { snapshot }))
    }

    fn material_refresh_snapshot(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
        snapshot: &mut dyn UiPropertySnapshot,
    ) {
        let Some(store) = world.get_resource::<UiDocumentStore>() else {
            return;
        };
        let Some(state) = store.get(canvas) else {
            return;
        };
        let Ok(fresh) = state.capture_material_property(element, parameter) else {
            return;
        };
        if let Some(saved) = snapshot.as_any_mut().downcast_mut::<MountMaterialSnapshot>() {
            saved.snapshot = fresh;
        }
    }

    fn material_restore_snapshot(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        parameter: &str,
        snapshot: &dyn UiPropertySnapshot,
    ) -> Result<(), UiPropertyError> {
        drop(validate_material_store(world, canvas, element, parameter, None)?);
        let Some(saved) = snapshot.as_any().downcast_ref::<MountMaterialSnapshot>() else {
            return Err(UiPropertyError::BindingInvalidated);
        };
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        state
            .restore_material_property(element, parameter, &saved.snapshot)
            .map(|_| ())
            .map_err(|_| UiPropertyError::BindingInvalidated)
    }

    fn is_element_alive(&self, world: &World, canvas: Entity, element: UiElementId) -> bool {
        if !world.is_alive(canvas) {
            return false;
        }
        let Some(store) = world.get_resource::<UiDocumentStore>() else {
            return false;
        };
        store.get(canvas).is_some_and(|state| state.resolve(element).is_ok())
    }

    fn canvas_effective_clock(&self, world: &World, canvas: Entity) -> Option<ClockId> {
        if let Some(comp) = world.get_component::<UICanvas>(canvas) {
            return Some(comp.effective_clock());
        }
        let store = world.get_resource::<UiDocumentStore>()?;
        store.get(canvas).map(|state| state.clock)
    }

    fn is_immediate_suppressed(
        &self,
        world: &World,
        canvas: Entity,
        element: UiElementId,
        target: &UiAnimTarget,
    ) -> bool {
        let Some(store) = world.get_resource::<UiDocumentStore>() else {
            return false;
        };
        let Some(state) = store.get(canvas) else {
            return false;
        };
        let Ok(idx) = state.resolve(element) else {
            return false;
        };
        target_suppressed(&state.nodes[idx as usize], target)
    }

    fn apply_track_writes(
        &self,
        world: &mut World,
        canvas: Entity,
        writes: &[UiCssPropertyWrite],
        finalize_composited_nodes: &[UiElementId],
    ) {
        let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
            return;
        };
        let Some(state) = store.get_mut(canvas) else {
            return;
        };
        let mut active_composited: Vec<u32> = Vec::new();
        for write in writes {
            let Ok(node_idx) = state.resolve(write.element) else {
                continue;
            };
            if target_suppressed(&state.nodes[node_idx as usize], &write.target) {
                continue;
            }
            match &write.target {
                UiAnimTarget::MaterialProperty(name) => {
                    match &write.value {
                        Some(value) => {
                            state.nodes[node_idx as usize]
                                .computed_style
                                .material_properties
                                .insert_in_place(name, value.clone());
                        }
                        None => {
                            state.nodes[node_idx as usize]
                                .computed_style
                                .material_properties
                                .remove(name);
                        }
                    }
                    if write.damage {
                        state.nodes[node_idx as usize].mark(DirtyFlags::PAINT_DIRTY);
                    }
                }
                UiAnimTarget::Longhand(property) => {
                    let Some(value) = &write.value else {
                        continue;
                    };
                    let Some(row) = descriptor(*property) else {
                        continue;
                    };
                    row.set_animatable_value(&mut state.nodes[node_idx as usize].computed_style, value);
                    let damage = row.damage();
                    if damage.contains(UiDamage::COMPOSITE)
                        && let Value::Float(multiplier) = value
                    {
                        if write.moving {
                            state.compositor_opacity.insert(node_idx, *multiplier as f32);
                            if !active_composited.contains(&node_idx) {
                                active_composited.push(node_idx);
                            }
                        } else {
                            state.compositor_opacity.remove(&node_idx);
                            if write.damage {
                                state.nodes[node_idx as usize].mark(DirtyFlags::PAINT_DIRTY);
                            }
                        }
                        continue;
                    }
                    if write.damage {
                        apply_property_damage(state, node_idx, damage);
                    }
                }
            }
        }
        for &element in finalize_composited_nodes {
            let Ok(node_idx) = state.resolve(element) else {
                continue;
            };
            if !active_composited.contains(&node_idx) && state.compositor_opacity.remove(&node_idx).is_some() {
                state.nodes[node_idx as usize].mark(DirtyFlags::PAINT_DIRTY);
            }
        }
    }

    fn publish_motion_events(&self, world: &mut World, canvas: Entity, events: &[(UiElementId, UiEventKey)]) {
        if events.is_empty() {
            return;
        }
        let resources = world.resources();
        let Some(store) = resources.borrow::<UiDocumentStore>() else {
            return;
        };
        let Some(state) = store.get(canvas) else {
            return;
        };
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(UiActionSink::new);
        let window = state.target_window;
        for &(element, key) in events {
            let Ok(node_idx) = state.resolve(element) else {
                continue;
            };
            if crate::systems::motion_events::wanted_for_node(
                state.dom(),
                &state.nodes[node_idx as usize],
                node_idx,
                key.id,
            ) {
                crate::systems::push_ui_event(
                    stream.as_mut(),
                    canvas,
                    UiActionSource::new(state, node_idx),
                    window,
                    key,
                    UiActionModifiers::EMPTY,
                    UiActionPayloadData::None,
                );
            }
        }
    }

    fn write_layer_value(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        target: &UiAnimTarget,
        value: Value,
        mark_damage: bool,
    ) -> Result<(), UiPropertyError> {
        let value = values::validated_value(value).ok_or(UiPropertyError::BindingInvalidated)?;
        drop(validate_canvas_element(world, canvas, element)?);
        let store = world
            .get_resource_mut::<UiDocumentStore>()
            .ok_or(UiPropertyError::BindingInvalidated)?;
        let state = store.get_mut(canvas).ok_or(UiPropertyError::TargetDestroyed)?;
        let node_idx = state.resolve(element).map_err(|_| UiPropertyError::TargetDestroyed)?;
        let stored = normalize_layer_value(target, value)?;
        if let Some(entry) = state.nodes[node_idx as usize]
            .timeline_overrides
            .iter_mut()
            .find(|entry| &entry.target == target && entry.count > 0)
        {
            entry.value = Some(stored.clone());
        }
        let damage = apply_target_value(&mut state.nodes[node_idx as usize].computed_style, target, &stored)?;
        if damage.contains(UiDamage::COMPOSITE) {
            state.compositor_opacity.remove(&node_idx);
            if mark_damage {
                state.nodes[node_idx as usize].mark(DirtyFlags::PAINT_DIRTY);
            }
        } else if mark_damage {
            apply_property_damage(state, node_idx, damage);
        }
        Ok(())
    }

    fn set_timeline_override(
        &self,
        world: &mut World,
        canvas: Entity,
        element: UiElementId,
        target: &UiAnimTarget,
        active: bool,
    ) {
        let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
            return;
        };
        let Some(state) = store.get_mut(canvas) else {
            return;
        };
        let Ok(node_idx) = state.resolve(element) else {
            return;
        };
        let node = &mut state.nodes[node_idx as usize];
        if active {
            node.released_timeline_targets.retain(|released| released != target);
            if let Some(entry) = node.timeline_overrides.iter_mut().find(|entry| &entry.target == target) {
                entry.count += 1;
            } else {
                node.timeline_overrides.push(crate::mounted::TimelineStyleOverride {
                    target: target.clone(),
                    count: 1,
                    value: None,
                });
            }
            return;
        }
        let Some(pos) = node.timeline_overrides.iter().position(|entry| &entry.target == target) else {
            return;
        };
        if node.timeline_overrides[pos].count > 1 {
            node.timeline_overrides[pos].count -= 1;
            return;
        }
        let removed = node.timeline_overrides.remove(pos);
        if !node.released_timeline_targets.contains(&removed.target) {
            node.released_timeline_targets.push(removed.target);
        }
        if let UiAnimTarget::Longhand(property) = target
            && let Some(row) = descriptor(*property)
            && row.damage().contains(UiDamage::COMPOSITE)
        {
            state.compositor_opacity.remove(&node_idx);
        }
        state.mark_dirty(node_idx, DirtyFlags::STYLE_DIRTY);
    }

    fn clear_timeline_overrides(&self, world: &mut World, canvas: Entity) {
        let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
            return;
        };
        let Some(state) = store.get_mut(canvas) else {
            return;
        };
        for node_idx in 0..state.nodes.len() {
            if !state.nodes[node_idx].timeline_overrides.is_empty() {
                let drained = std::mem::take(&mut state.nodes[node_idx].timeline_overrides);
                for entry in drained {
                    if entry.count > 0 && !state.nodes[node_idx].released_timeline_targets.contains(&entry.target) {
                        state.nodes[node_idx].released_timeline_targets.push(entry.target);
                    }
                }
                state.compositor_opacity.remove(&(node_idx as u32));
                state.mark_dirty(node_idx as u32, DirtyFlags::STYLE_DIRTY);
            }
        }
    }
}

fn normalize_layer_value(target: &UiAnimTarget, value: Value) -> Result<Value, UiPropertyError> {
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
                Value::Float(v) => Value::from_f32(match row.name() {
                    "opacity" => (v as f32).clamp(0.0, 1.0),
                    "font-weight" => (v as f32).clamp(1.0, 1000.0),
                    "aspect-ratio" => (v as f32).max(f32::MIN_POSITIVE),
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
                    | "text-stroke-width"
                    | "outline-width" => (v as f32).max(0.0),
                    _ => v as f32,
                }),
                other => other,
            })
        }
    }
}

fn apply_target_value(
    style: &mut acacia_ui_style::ComputedStyle,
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
            row.set_animatable_value(style, value);
            Ok(row.damage())
        }
    }
}

/// Re-apply active timeline overrides onto `computed` after CSS and script layers resolve.
pub(crate) fn reapply_timeline_overrides(
    node: &crate::mounted::MountedNode,
    computed: &mut acacia_ui_style::ComputedStyle,
) {
    for entry in &node.timeline_overrides {
        if entry.count > 0
            && let Some(value) = &entry.value
        {
            let _ = apply_target_value(computed, &entry.target, value);
        }
    }
}

/// Resolve `"material-<name>"` or a canonical CSS longhand name into a [`UiAnimTarget`].
pub fn resolve_anim_target(property: &str) -> Option<UiAnimTarget> {
    if let Some(parameter) = property.strip_prefix("material-") {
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

/// Resolve an authored element selector (`#id`, CSS selector, or bare `data-acacia-id`) on `canvas`.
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
        .dom()
        .nodes
        .iter()
        .position(|node| node.is_element() && node.local_id.as_deref() == Some(selector))?;
    Some(state.identify(idx as u32))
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
