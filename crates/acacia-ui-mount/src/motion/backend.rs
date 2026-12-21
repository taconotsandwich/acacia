use acacia_core::{ClockId, Entity};
use acacia_ecs::World;
use acacia_ui_api::action::UIEventKey;
use acacia_ui_api::motion::{UIAnimTarget, UICssPropertyWrite, UIPropertyBackend, UIPropertyWriteLayer};
use acacia_ui_api::{UIActionModifiers, UIActionPayloadData, UIElementId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{UIDamage, descriptor};
use acacia_value::Value;

use super::targets::{apply_property_damage, is_author_important, restore_cascaded_longhand};
use crate::action_events::{UIActionSink, UIActionSource};
use crate::canvas::UICanvas;
use crate::components::UIComputedStyle;
use crate::mounted::UIDocumentStore;

pub struct MountUIPropertyBackend;

impl UIPropertyBackend for MountUIPropertyBackend {
    fn is_element_alive(&self, world: &World, canvas: Entity, element: UIElementId) -> bool {
        if !world.is_alive(canvas) {
            return false;
        }
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return false;
        };
        store
            .get(canvas)
            .is_some_and(|state| state.resolve(world, element).is_ok())
    }

    fn canvas_effective_clock(&self, world: &World, canvas: Entity) -> Option<ClockId> {
        if let Some(comp) = world.get_component::<UICanvas>(canvas) {
            return Some(comp.effective_clock());
        }
        let store = world.get_resource::<UIDocumentStore>()?;
        store.get(canvas).map(|state| state.clock)
    }

    fn interpolate_target(&self, target: &UIAnimTarget, from: &Value, to: &Value, progress: f32) -> Value {
        let style_target = match target {
            UIAnimTarget::Longhand(id) => acacia_ui_style::AnimationTarget::Longhand(*id),
            UIAnimTarget::MaterialProperty(name) => acacia_ui_style::AnimationTarget::MaterialProperty(name.clone()),
        };
        acacia_ui_style::interpolate(&style_target, from, to, progress)
    }

    fn apply_track_writes(
        &self,
        world: &mut World,
        canvas: Entity,
        writes: &[UICssPropertyWrite],
        finalize_composited_nodes: &[UIElementId],
    ) {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            let mut active_composited: Vec<Entity> = Vec::new();
            for write in writes {
                let Ok(node_idx) = state.resolve(world, write.element) else {
                    continue;
                };
                if write.layer == UIPropertyWriteLayer::CssAnimation
                    && is_author_important(world, state, node_idx, &write.target)
                {
                    if let UIAnimTarget::Longhand(property) = write.target
                        && descriptor(property).is_some_and(|row| row.damage().contains(UIDamage::COMPOSITE))
                        && world
                            .get_component_mut::<UIComputedStyle>(node_idx)
                            .is_some_and(|s| s.compositor_opacity.take().is_some())
                    {
                        state.mark_local(world, node_idx, DirtyFlags::PAINT_DIRTY);
                    }
                    continue;
                }
                match &write.target {
                    UIAnimTarget::MaterialProperty(name) => {
                        if let Some(style) = world.get_component_mut::<UIComputedStyle>(node_idx) {
                            match &write.value {
                                Some(value) => {
                                    style.computed.material_properties.insert_in_place(name, value.clone());
                                }
                                None => {
                                    style.computed.material_properties.remove(name);
                                }
                            }
                            if write.damage {
                                state.mark_local(world, node_idx, DirtyFlags::PAINT_DIRTY);
                            }
                        }
                    }
                    UIAnimTarget::Longhand(property) => {
                        let Some(value) = &write.value else {
                            restore_cascaded_longhand(world, state, node_idx, *property);
                            continue;
                        };
                        let Some(row) = descriptor(*property) else {
                            continue;
                        };
                        if let Some(style) = world.get_component_mut::<UIComputedStyle>(node_idx) {
                            row.set_keyframe_value(&mut style.computed, value);
                        }
                        let damage = row.damage();
                        if damage.contains(UIDamage::COMPOSITE)
                            && let Value::Float(multiplier) = value
                        {
                            if write.moving {
                                if let Some(style) = world.get_component_mut::<UIComputedStyle>(node_idx) {
                                    style.compositor_opacity = Some(*multiplier as f32);
                                }
                                if !active_composited.contains(&node_idx) {
                                    active_composited.push(node_idx);
                                }
                            } else {
                                if let Some(style) = world.get_component_mut::<UIComputedStyle>(node_idx) {
                                    style.compositor_opacity = None;
                                }
                                if write.damage {
                                    state.mark_local(world, node_idx, DirtyFlags::PAINT_DIRTY);
                                }
                            }
                            continue;
                        }
                        if write.damage {
                            apply_property_damage(world, state, node_idx, damage);
                        }
                    }
                }
            }
            for &element in finalize_composited_nodes {
                let Ok(node_idx) = state.resolve(world, element) else {
                    continue;
                };
                if !active_composited.contains(&node_idx)
                    && world
                        .get_component_mut::<UIComputedStyle>(node_idx)
                        .is_some_and(|s| s.compositor_opacity.take().is_some())
                {
                    state.mark_local(world, node_idx, DirtyFlags::PAINT_DIRTY);
                }
            }
        });
    }

    fn publish_motion_events(&self, world: &mut World, canvas: Entity, events: &[(UIElementId, UIEventKey)]) {
        if events.is_empty() {
            return;
        }
        let mut queued = false;
        {
            let resources = world.resources();
            let Some(store) = resources.borrow::<UIDocumentStore>() else {
                return;
            };
            let Some(state) = store.get(canvas) else {
                return;
            };
            let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
            let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
            let window = state.target_window;
            for &(element, key) in events {
                let Ok(node_idx) = state.resolve(world, element) else {
                    continue;
                };
                if crate::systems::motion_events::heard(world, state, node_idx, key.id, key.phase) {
                    crate::systems::push_ui_event(
                        world,
                        state,
                        stream.as_mut(),
                        canvas,
                        UIActionSource::new(world, state, node_idx),
                        window,
                        key,
                        UIActionModifiers::EMPTY,
                        UIActionPayloadData::None,
                    );
                    queued = true;
                }
            }
        }
        if queued {
            while crate::action_events::dispatch::dispatch_next(world).is_some() {}
        }
    }
}
