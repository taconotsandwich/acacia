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
use acacia_api_desc::{ComponentDescriptor, DescriptorManifest, DescriptorValue, FieldDescriptor};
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
        .map(|descriptor| {
            let mut component = descriptor.component_descriptor.clone();
            // The registry's `default_fn` is the authoritative source of a
            // native component's real defaults (e.g. MeshRenderer3D's
            // `Enabled = true`). The cloned `ComponentDescriptor` only carries
            // field *types*, so without this its bool fields would seed as
            // `false`. Harvest the default TOML table and copy each field's
            // value into `FieldDescriptor.default_value` so downstream editor
            // consumers (add-component seeding, inspector display,
            // reset-to-default) read the correct value.
            if let Some(default_fn) = descriptor.default_fn.as_ref() {
                if let toml::Value::Table(table) = default_fn() {
                    seed_field_defaults(&mut component, &table);
                }
            }
            component
        })
        .collect();
    manifest
}

/// Copy default values from a harvested TOML table into the matching fields of
/// `component`, recursing into nested `Table` fields.
fn seed_field_defaults(
    component: &mut ComponentDescriptor,
    table: &toml::map::Map<String, toml::Value>,
) {
    seed_fields(&mut component.fields, table);
}

fn seed_fields(fields: &mut [FieldDescriptor], table: &toml::map::Map<String, toml::Value>) {
    for field in fields {
        let Some(value) = table.get(&field.name) else {
            continue;
        };
        if let acacia_api_desc::FieldType::Table {
            fields: nested_fields,
        } = &mut field.ty
        {
            if let toml::Value::Table(nested) = value {
                seed_fields(nested_fields, nested);
            }
        }
        field.default_value = Some(DescriptorValue(toml_to_json(value)));
    }
}

/// Convert a harvested TOML value into the `serde_json::Value` representation
/// stored in `FieldDescriptor.default_value`. The editor's
/// `descriptor_value_to_toml` reverses this exactly: floats stay floats (so
/// `as_i64()` returns `None` and the value round-trips to `Float`), integers
/// stay integers, and tables/arrays recurse.
fn toml_to_json(value: &toml::Value) -> serde_json::Value {
    match value {
        toml::Value::Boolean(value) => serde_json::Value::Bool(*value),
        toml::Value::Integer(value) => serde_json::Value::Number((*value).into()),
        toml::Value::Float(value) => serde_json::Number::from_f64(*value)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        toml::Value::String(value) => serde_json::Value::String(value.clone()),
        toml::Value::Datetime(value) => serde_json::Value::String(value.to_string()),
        toml::Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(toml_to_json).collect())
        }
        toml::Value::Table(values) => serde_json::Value::Object(
            values
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_json(value)))
                .collect(),
        ),
    }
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

    fn component<'a>(manifest: &'a DescriptorManifest, name: &str) -> &'a ComponentDescriptor {
        manifest
            .components
            .iter()
            .find(|component| component.name == name)
            .unwrap_or_else(|| panic!("manifest missing `{name}` component"))
    }

    fn field<'a>(component: &'a ComponentDescriptor, name: &str) -> &'a FieldDescriptor {
        component
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap_or_else(|| panic!("`{}` missing `{name}` field", component.name))
    }

    /// Regression: native components must surface their real `Default` values in
    /// `FieldDescriptor.default_value`. Harvesting only the cloned
    /// `ComponentDescriptor` discarded the registry's `default_fn`, so bool
    /// fields seeded as `false` (a fresh MeshRenderer3D arrived with `Enabled`
    /// and `CastsShadows` unchecked). With the `default_fn` harvest in place
    /// these carry `true`.
    #[test]
    fn mesh_renderer_bool_defaults_are_true() {
        let manifest = build_builtin_manifest();
        let mesh = component(&manifest, "MeshRenderer3D");

        for field_name in ["Enabled", "CastsShadows"] {
            let value = field(mesh, field_name)
                .default_value
                .as_ref()
                .unwrap_or_else(|| panic!("MeshRenderer3D.{field_name} has no default_value"));
            assert_eq!(
                value,
                &DescriptorValue::new(true),
                "MeshRenderer3D.{field_name} default should be true"
            );
        }
    }

    /// Lights register through `register_with_default_component_descriptor`, so
    /// their `default_fn` is `toml::Value::try_from(T::default())`. The harvest
    /// must thread that through too: `DirectionalLight3D`'s `enabled` field
    /// defaults to `true`.
    #[test]
    fn directional_light_enabled_default_is_true() {
        let manifest = build_builtin_manifest();
        let light = component(&manifest, "DirectionalLight3D");
        let value = field(light, "enabled")
            .default_value
            .as_ref()
            .expect("DirectionalLight3D.enabled has no default_value");
        assert_eq!(value, &DescriptorValue::new(true));
    }

    /// The harvested defaults must round-trip back through the editor's
    /// `descriptor_value_to_toml`: floats stay floats, integers stay integers.
    /// MeshRenderer3D's `SortLayer`/`SortOrder` are integer defaults; asserting
    /// they harvest as JSON integers guards the int-vs-float conversion.
    #[test]
    fn integer_defaults_harvest_as_integers() {
        let manifest = build_builtin_manifest();
        let mesh = component(&manifest, "MeshRenderer3D");
        let value = field(mesh, "SortLayer")
            .default_value
            .as_ref()
            .expect("MeshRenderer3D.SortLayer has no default_value");
        assert_eq!(value, &DescriptorValue::new(0i64));
        assert!(
            value.0.as_i64().is_some(),
            "integer default should harvest as a JSON integer, got {:?}",
            value.0
        );
    }
}
