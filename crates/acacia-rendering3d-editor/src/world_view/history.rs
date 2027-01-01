//! The package's components the World View edits in place of loading its world
//! again, and what its components keep from earlier frames, started over when
//! it does.

use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::world_view::extensions::{WorldViewExtension, WorldViewExtensionProvider};
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode};
use acacia_line::TrailRenderer;
use acacia_render3d::{InstancedMeshRenderer, LodCrossfade, LodIndex};

struct ComponentHistory;

/// The components whose drawing follows from their values. A camera is not
/// one: it keeps the exposure it adapted to.
const EDITED_IN_PLACE: [&str; 7] = [
    "acacia.render3d.DirectionalLight3D",
    "acacia.render3d.DiscLight",
    "acacia.render3d.MeshFilter",
    "acacia.render3d.MeshRenderer",
    "acacia.render3d.PointLight3D",
    "acacia.render3d.RectLight",
    "acacia.render3d.SpotLight3D",
];

impl WorldViewExtension for ComponentHistory {
    fn components_edited_in_place(&self) -> &'static [&'static str] {
        &EDITED_IN_PLACE
    }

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
