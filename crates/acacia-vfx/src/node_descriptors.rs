//! Node component descriptors for the VFX emitter components.
//!
//! The particle emitters are registered as ECS components in
//! [`VfxPlugin::build`](crate::plugin::VfxPlugin) via `register_component`, but
//! the engine's node serialization layer ([`acacia_node`]) resolves a saved
//! component through a [`NodeComponentDescriptor`] keyed by a stable
//! [`DescriptorKey`](acacia_api_desc::DescriptorKey). Without that descriptor,
//! saving/inspecting/round-tripping a scene that contains an emitter fails to
//! resolve a descriptor (the key `acacia.particles3d.ParticleSystem3D` /
//! `acacia.particles2d.ParticleSystem2D` is mapped in
//! `acacia_node::default_descriptor_key_for_component` but nothing registers
//! under it).
//!
//! This mirrors `acacia_render3d::node_descriptors` for analogous plain-serde
//! components (e.g. `BillboardRenderer`): each emitter is registered via
//! [`NodeComponentRegistry::register_with_default_component_descriptor`], which
//! reuses the derived `serde` serialize/deserialize (so the on-disk authored
//! format is unchanged — the same 5 authored fields) and attaches authored
//! field metadata for the editor. Deserialization still routes through the
//! emitter's `#[serde(from = ...Authored)]` shadow, so `auto_play` initializes
//! the runtime playback state exactly as it does everywhere else.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

macro_rules! enum_field {
    ($name:expr, $display_name:expr, $variants:expr $(,)?) => {
        field(
            $name,
            $display_name,
            desc::enum_field_type!($variants
                .iter()
                .map(|variant| variant.to_string())
                .collect()),
        )
    };
}

#[cfg(feature = "particles2d")]
use crate::emitter::ParticleSystem2D;
#[cfg(feature = "particles3d")]
use crate::emitter::ParticleSystem3D;

/// Register node descriptors for both particle emitter components.
///
/// Called from [`VfxPlugin::build`](crate::plugin::VfxPlugin) alongside the
/// `register_component` calls. Each registration self-guards against a
/// duplicate so re-running the plugin (or layering another plugin that already
/// registered the emitters) is a no-op.
pub fn register_emitter_descriptors(registry: &mut NodeComponentRegistry) {
    #[cfg(feature = "particles3d")]
    register_particle_emitter_descriptor(registry);
    #[cfg(feature = "particles2d")]
    register_particle_emitter_2d_descriptor(registry);
}

/// Register the [`ParticleSystem3D`] (3D) node descriptor under the key
/// `acacia.particles3d.ParticleSystem3D`.
#[cfg(feature = "particles3d")]
pub fn register_particle_emitter_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("ParticleSystem3D").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<ParticleSystem3D>(
        "ParticleSystem3D",
        vfx_descriptor("ParticleSystem3D", "Particle Emitter", emitter_fields()),
    );
}

/// Register the [`ParticleSystem2D`] node descriptor under the key
/// `acacia.particles2d.ParticleSystem2D`.
#[cfg(feature = "particles2d")]
pub fn register_particle_emitter_2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("ParticleSystem2D").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<ParticleSystem2D>(
        "ParticleSystem2D",
        vfx_descriptor("ParticleSystem2D", "Particle Emitter 2D", emitter_fields()),
    );
}

/// Authored (serde-visible) fields shared by both emitters. These match the
/// `#[serde(from = ...Authored)]` shadow in [`crate::emitter`]: `effect`,
/// `backend`, `seed`, `max_particles`, `auto_play`, `sorting_order`. The runtime simulation
/// fields are `#[serde(skip)]` and intentionally absent here.
fn emitter_fields() -> Vec<desc::FieldDescriptor> {
    vec![
        asset_ref_field("effect", "Effect"),
        enum_field!("backend", "Backend", &["Cpu", "Gpu"]),
        field("seed", "Seed", desc::FieldType::U64),
        enum_field!("seed_mode", "Seed Mode", &["Fixed", "Random"]),
        field("max_particles", "Max Particles", desc::FieldType::U32),
        field("auto_play", "Auto Play", desc::FieldType::Bool),
        field("simulation_speed", "Simulation Speed", desc::FieldType::F32),
        field("sorting_order", "Sorting Order", desc::FieldType::I32),
        enum_field!(
            "finished_action",
            "Finished Action",
            &["None", "Disable", "Destroy"]
        ),
        field(
            "parameters",
            "Parameters",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field("name", "Name", desc::FieldType::String),
                        enum_field!(
                            "type",
                            "Type",
                            &["Float", "Int", "Bool", "Vec2", "Vec3", "Color"]
                        ),
                        field("value", "Value", desc::FieldType::Vec4),
                    ],
                }),
            },
        ),
    ]
}

fn vfx_descriptor(
    name: &'static str,
    _display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    // A particle emitter spawns into world space, so it requires a node of its
    // dimension. `ParticleSystem3D` is 3D; `ParticleSystem2D` is 2D.
    let dimension = if name.ends_with("2D") {
        desc::ComponentDimension::Requires2D
    } else {
        desc::ComponentDimension::Requires3D
    };
    #[cfg(feature = "authoring")]
    let _display_name = dimensioned_component_display_name(name, _display_name);
    let key = if name.ends_with("2D") {
        "acacia.particles2d.ParticleSystem2D"
    } else {
        "acacia.particles3d.ParticleSystem3D"
    };
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(key).unwrap(),
        name,
        _display_name,
        desc::ComponentCategory::Custom("vfx".to_string()),
        desc::ComponentClassification::authoring(),
        dimension,
    );
    descriptor.fields = fields;
    descriptor
}

#[cfg(feature = "authoring")]
fn dimensioned_component_display_name(
    name: &'static str,
    display_name: &'static str,
) -> &'static str {
    if name.ends_with("2D") || name.ends_with("3D") {
        name
    } else {
        display_name
    }
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

fn asset_ref_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::AssetRef { asset_type: None },
    )
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
