//! Node component descriptors for the particle system components.
//!
//! The particle systems are registered as ECS components in
//! [`VfxPlugin::build`](crate::plugin::VfxPlugin) via `register_component`, but
//! the engine's node serialization layer ([`acacia_node`]) resolves a saved
//! component through a [`NodeComponentDescriptor`] keyed by a stable
//! [`DescriptorKey`](acacia_api_desc::DescriptorKey):
//! `acacia.particles3d.CpuParticleSystem3D`,
//! `acacia.particles3d.GpuParticleSystem3D`,
//! `acacia.particles2d.CpuParticleSystem2D` and
//! `acacia.particles2d.GpuParticleSystem2D`.
//!
//! This mirrors `acacia_render3d::node_descriptors` for analogous plain-serde
//! components (e.g. `BillboardRenderer`): each system is registered via
//! [`NodeComponentRegistry::register_with_default_component_descriptor`], which
//! reuses the derived `serde` serialize/deserialize and attaches authored
//! field metadata for the editor. Deserialization still routes through the
//! system's `#[serde(from = ...Authored)]` shadow, so `auto_play` initializes
//! the runtime playback state exactly as it does everywhere else.

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

macro_rules! enum_field {
    ($name:expr_2021, $display_name:expr_2021, $variants:expr_2021 $(,)?) => {
        field(
            $name,
            $display_name,
            desc::enum_field_type!(
                $variants
                    .iter()
                    .map(|variant| variant.to_string())
                    .collect()
            ),
        )
    };
}

#[cfg(feature = "particles2d")]
use crate::emitter::{CpuParticleSystem2D, GpuParticleSystem2D};
#[cfg(feature = "particles3d")]
use crate::emitter::{CpuParticleSystem3D, GpuParticleSystem3D};

/// Register node descriptors for every particle system component.
///
/// Called from [`VfxPlugin::build`](crate::plugin::VfxPlugin) alongside the
/// `register_component` calls. Each registration self-guards against a
/// duplicate so re-running the plugin (or layering another plugin that already
/// registered the systems) is a no-op.
pub fn register_emitter_descriptors(registry: &mut NodeComponentRegistry) {
    #[cfg(feature = "particles3d")]
    register_particle_system_3d_descriptors(registry);
    #[cfg(feature = "particles2d")]
    register_particle_system_2d_descriptors(registry);
}

/// Register the [`CpuParticleSystem3D`] and [`GpuParticleSystem3D`] node
/// descriptors.
#[cfg(feature = "particles3d")]
pub fn register_particle_system_3d_descriptors(registry: &mut NodeComponentRegistry) {
    register::<CpuParticleSystem3D>(registry, &CPU_3D);
    register::<GpuParticleSystem3D>(registry, &GPU_3D);
}

/// Register the [`CpuParticleSystem2D`] and [`GpuParticleSystem2D`] node
/// descriptors.
#[cfg(feature = "particles2d")]
pub fn register_particle_system_2d_descriptors(registry: &mut NodeComponentRegistry) {
    register::<CpuParticleSystem2D>(registry, &CPU_2D);
    register::<GpuParticleSystem2D>(registry, &GPU_2D);
}

/// How one particle system component appears to node files and the editor.
struct SystemDescriptor {
    name: &'static str,
    icon: &'static str,
    key: &'static str,
    /// The component group of the dimension's particle systems: the key a
    /// reference to the parent type (`ParticleSystem3D`) names, which either
    /// system of the dimension satisfies.
    group: &'static str,
    dimension: desc::ComponentDimension,
}

#[cfg(feature = "particles3d")]
const CPU_3D: SystemDescriptor = SystemDescriptor {
    name: "CpuParticleSystem3D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles3d.CpuParticleSystem3D",
    group: "acacia.particles3d.ParticleSystem3D",
    dimension: desc::ComponentDimension::Requires3D,
};

#[cfg(feature = "particles3d")]
const GPU_3D: SystemDescriptor = SystemDescriptor {
    name: "GpuParticleSystem3D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles3d.GpuParticleSystem3D",
    group: "acacia.particles3d.ParticleSystem3D",
    dimension: desc::ComponentDimension::Requires3D,
};

#[cfg(feature = "particles2d")]
const CPU_2D: SystemDescriptor = SystemDescriptor {
    name: "CpuParticleSystem2D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles2d.CpuParticleSystem2D",
    group: "acacia.particles2d.ParticleSystem2D",
    dimension: desc::ComponentDimension::Requires2D,
};

#[cfg(feature = "particles2d")]
const GPU_2D: SystemDescriptor = SystemDescriptor {
    name: "GpuParticleSystem2D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles2d.GpuParticleSystem2D",
    group: "acacia.particles2d.ParticleSystem2D",
    dimension: desc::ComponentDimension::Requires2D,
};

#[cfg(any(feature = "particles2d", feature = "particles3d"))]
fn register<C>(registry: &mut NodeComponentRegistry, system: &SystemDescriptor)
where
    C: 'static + Default + Send + Sync + serde::Serialize + serde::de::DeserializeOwned,
{
    if registry.get_by_name(system.name).is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<C>(
        system.name,
        vfx_descriptor(system, emitter_fields()),
    );
}

/// Authored (serde-visible) fields shared by every particle system. These
/// match the `#[serde(from = ...Authored)]` shadow in [`crate::emitter`]. The
/// runtime simulation fields are `#[serde(skip)]` and intentionally absent
/// here.
fn emitter_fields() -> Vec<desc::FieldDescriptor> {
    vec![
        asset_ref_field("effect", "Effect"),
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
    system: &SystemDescriptor,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    // A particle system spawns into world space, so it requires a node of
    // its dimension. Its editor name is its type name.
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(system.key).unwrap(),
        system.name,
        system.name,
        desc::ComponentCategory::Custom("vfx".to_string()),
        desc::ComponentClassification::authoring(),
        system.dimension,
    )
    .with_icon(system.icon);
    descriptor.fields = fields;
    descriptor.in_group(desc::DescriptorKey::new(system.group).unwrap())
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
