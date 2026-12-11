use acacia_core::{ClockId, Entity};
use acacia_ecs::World;
use acacia_ui_api::action::UiEventKey;
use acacia_ui_api::motion::{UiAnimTarget, UiCssPropertyWrite, UiPropertyBackend, UiPropertyWriteLayer};
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiElementId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{UiDamage, descriptor};
use acacia_value::Value;

use super::targets::{apply_property_damage, is_author_important, restore_cascaded_longhand};
use crate::action_events::{UiActionSink, UiActionSource};
use crate::canvas::UICanvas;
use crate::mounted::{MountedNode, UiDocumentStore};

pub struct MountUiPropertyBackend;

fn target_suppressed(node: &MountedNode, target: &UiAnimTarget) -> bool {
    match target {
        UiAnimTarget::Longhand(id) => node.immediate_styles.contains(id),
        UiAnimTarget::MaterialProperty(name) => node.holds_material_property(name),
    }
}

impl UiPropertyBackend for MountUiPropertyBackend {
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
        state
            .view()
            .live_node(idx)
            .is_some_and(|live| target_suppressed(live.state(), target))
    }

    fn interpolate_target(&self, target: &UiAnimTarget, from: &Value, to: &Value, progress: f32) -> Value {
        let style_target = match target {
            UiAnimTarget::Longhand(id) => acacia_ui_style::AnimationTarget::Longhand(*id),
            UiAnimTarget::MaterialProperty(name) => acacia_ui_style::AnimationTarget::MaterialProperty(name.clone()),
        };
        acacia_ui_style::interpolate(&style_target, from, to, progress)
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
            if state
                .view()
                .live_node(node_idx)
                .is_none_or(|live| target_suppressed(live.state(), &write.target))
            {
                continue;
            }
            if write.layer == UiPropertyWriteLayer::CssAnimation && is_author_important(state, node_idx, &write.target)
            {
                if let UiAnimTarget::Longhand(property) = write.target
                    && descriptor(property).is_some_and(|row| row.damage().contains(UiDamage::COMPOSITE))
                    && state.compositor_opacity.remove(&node_idx).is_some()
                    && let Some(mut live) = state.live_node_mut(node_idx)
                {
                    live.mark_local(DirtyFlags::PAINT_DIRTY);
                }
                continue;
            }
            match &write.target {
                UiAnimTarget::MaterialProperty(name) => {
                    if let Some(mut live) = state.live_node_mut(node_idx) {
                        match &write.value {
                            Some(value) => {
                                live.state_mut()
                                    .computed_style
                                    .material_properties
                                    .insert_in_place(name, value.clone());
                            }
                            None => {
                                live.state_mut().computed_style.material_properties.remove(name);
                            }
                        }
                        if write.damage {
                            live.mark_local(DirtyFlags::PAINT_DIRTY);
                        }
                    }
                }
                UiAnimTarget::Longhand(property) => {
                    let Some(value) = &write.value else {
                        restore_cascaded_longhand(state, node_idx, *property);
                        continue;
                    };
                    let Some(row) = descriptor(*property) else {
                        continue;
                    };
                    if let Some(mut live) = state.live_node_mut(node_idx) {
                        row.set_keyframe_value(&mut live.state_mut().computed_style, value);
                    }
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
                            if write.damage
                                && let Some(mut live) = state.live_node_mut(node_idx)
                            {
                                live.mark_local(DirtyFlags::PAINT_DIRTY);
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
            if !active_composited.contains(&node_idx)
                && state.compositor_opacity.remove(&node_idx).is_some()
                && let Some(mut live) = state.live_node_mut(node_idx)
            {
                live.mark_local(DirtyFlags::PAINT_DIRTY);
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
            let Some(live) = state.view().live_node(node_idx) else {
                continue;
            };
            if crate::systems::motion_events::wanted_for_node(state.dom(), live.state(), node_idx, key.id, key.phase) {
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
}
