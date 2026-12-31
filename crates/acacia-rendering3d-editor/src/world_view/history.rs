//! What the package's components keep from earlier frames, started over when
//! the World View moves nodes in place of loading its world again.

use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::world_view::extensions::{WorldViewExtension, WorldViewExtensionProvider};
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode};
use acacia_line::TrailRenderer;
use acacia_render3d::{InstancedMeshRenderer, LodCrossfade, LodIndex};

struct ComponentHistory;

impl WorldViewExtension for ComponentHistory {
    /// A trail holds the path its node took, a probe that captures the scene
    /// holds an image of it, which any node of the world may be in, and the
    /// instances of a renderer count a move as motion: a load starts all of
    /// them over. A level of detail follows from the one before
    /// it, so each starts again at the finest.
    fn start_over(&self, world: &mut World) -> bool {
        let mut kept = false;
        world.for_each_instance::<TrailRenderer>(IncludeInactive, |_, _| kept = true);
        world.for_each_instance::<ReflectionProbe>(IncludeInactive, |_, probe| {
            kept |= probe.mode() == ReflectionProbeMode::Realtime;
        });
        world.for_each_instance::<InstancedMeshRenderer>(IncludeInactive, |_, many| {
            kept |= many.instance_count() > 0;
        });
        if kept {
            return false;
        }
        let mut chosen = Vec::new();
        world.for_each_instance::<LodIndex>(IncludeInactive, |entity, _| chosen.push(entity));
        for entity in chosen {
            world.remove_component::<LodIndex>(entity);
            world.remove_component::<LodCrossfade>(entity);
        }
        true
    }
}

const COMPONENT_HISTORY: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering3d",
    order: 45,
    create: || Box::new(ComponentHistory),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(COMPONENT_HISTORY);
}

#[cfg(test)]
#[path = "../tests/world_view_history.rs"]
mod tests;
