//! Built-in component descriptor manifest assembly.
//!
//! The editor core (`acacia-editor`) is deliberately decoupled from engine
//! domain crates: it only knows the schema types in `acacia-api-desc`. The
//! concrete set of authoring components ships with the engine, so this crate is
//! responsible for harvesting it. It spins up a headless [`App`], lets the
//! engine plugins populate a [`NodeComponentRegistry`] at build time, and
//! snapshots the resulting [`ComponentDescriptor`]s into a [`DescriptorManifest`]
//! both the Slint shell and the headless CLI inject into their `EditorHost`.
//!
//! No `run()`/`run_once()` is invoked -- plugin `build` is the only phase that
//! touches the registry, and every plugin used here is headless-safe (no GPU,
//! window, or audio-device access). The plugin order matters: `NodePlugin` must
//! come first because it creates the registry and the downstream plugins only
//! register their descriptors when the registry already exists.

use acacia_animation::AnimationPlugin;
use acacia_api_desc::DescriptorManifest;
use acacia_app::{App, MinimalPlugins};
use acacia_audio::AudioPlugin;
use acacia_navigation::NavigationPlugin;
use acacia_node::{NodeComponentRegistry, NodePlugin};
use acacia_physics::PhysicsPlugin;
use acacia_render::RenderGraphPlugin;
use acacia_terrain::TerrainPlugin;
use acacia_vfx::VfxPlugin;

/// Assemble the manifest of built-in authoring components by harvesting the
/// descriptors registered by the engine plugins during their headless `build`
/// phase.
pub fn build_builtin_manifest() -> DescriptorManifest {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    // NodePlugin first: it creates the NodeComponentRegistry (and registers
    // Layers / transforms). The render, physics, and audio plugins only add
    // their descriptors when the registry already exists.
    app.add_plugin(NodePlugin);
    app.add_plugin(RenderGraphPlugin);
    app.add_plugin(PhysicsPlugin);
    app.add_plugin(AnimationPlugin);
    // `without_output` keeps audio fully headless: it opens no output device and
    // wires the command channel to a no-op sink.
    app.add_plugin(AudioPlugin::without_output());

    // Subsystems that landed after the editor branched. Each registers its
    // authoring component descriptors into the registry during `build` and is
    // headless-safe (descriptor registration is guarded on the registry; the
    // GPU render paths live in separate *RenderPlugin types we don't add here).
    // VFX particles (ParticleEmitter / ParticleEmitter2D).
    app.add_plugin(VfxPlugin);
    // Heightmap terrain (Terrain).
    app.add_plugin(TerrainPlugin);
    // Navigation (NavMeshSurface / Agent / Obstacle / AreaModifier / OffMeshLink).
    app.add_plugin(NavigationPlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    let mut manifest = DescriptorManifest::new();
    manifest.components = registry
        .descriptors()
        .map(|descriptor| descriptor.component_descriptor.clone())
        .collect();
    manifest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest must carry every core authoring component the inspector is
    /// expected to render typed. This guards both the plugin set and their build
    /// ordering: drop a plugin and one of these names disappears.
    #[test]
    fn builtin_manifest_contains_core_authoring_components() {
        let manifest = build_builtin_manifest();
        let names: Vec<&str> = manifest
            .components
            .iter()
            .map(|component| component.name.as_str())
            .collect();

        for expected in [
            "Camera3D",
            "MeshRenderer3D",
            "DirectionalLight3D",
            "PointLight3D",
            "SpotLight3D",
            "Collider3D",
            "Rigidbody3D",
            "AudioListener3D",
            "Layers",
        ] {
            assert!(
                names.contains(&expected),
                "built-in manifest is missing the `{expected}` authoring component; got {names:?}"
            );
        }
    }

    /// The subsystems that landed after the editor branched (vfx particles,
    /// terrain, navigation) must also surface in the manifest. This guards the
    /// `VfxPlugin` / `TerrainPlugin` / `NavigationPlugin` additions to the
    /// harvest: drop one and its components disappear from the inspector.
    #[test]
    fn builtin_manifest_contains_new_subsystem_components() {
        let manifest = build_builtin_manifest();
        let names: Vec<&str> = manifest
            .components
            .iter()
            .map(|component| component.name.as_str())
            .collect();

        for expected in [
            "ParticleEmitter",
            "ParticleEmitter2D",
            "Terrain",
            "NavMeshSurface",
            "NavMeshAgent",
            "NavMeshObstacle",
            "NavMeshAreaModifier",
            "OffMeshLink",
        ] {
            assert!(
                names.contains(&expected),
                "built-in manifest is missing the `{expected}` authoring component; got {names:?}"
            );
        }
    }
}
