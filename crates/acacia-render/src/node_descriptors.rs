use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::components::{BillboardRenderer, ParticleSystem, SkinnedMeshRenderer};
use crate::light::{DirectionalLight, PointLight, SpotLight};

pub fn register_skinned_mesh_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "SkinnedMeshRenderer3D";
    let type_id = ComponentTypeId::of::<SkinnedMeshRenderer>();
    let serialize_fn: acacia_node::SerializeFn = std::sync::Arc::new(|world, entity| {
        world
            .get_component::<SkinnedMeshRenderer>(entity)
            .map(|_| toml::Value::Table(toml::Table::new()))
    });
    let deserialize_fn: acacia_node::DeserializeFn =
        std::sync::Arc::new(move |world, entity, value| {
            if !value.is_table() {
                return Err(NodeError::ComponentDeserialize {
                    component: schema_name.to_string(),
                    message: "expected TOML table".to_string(),
                });
            }
            world.add_component(entity, SkinnedMeshRenderer::default());
            Ok(())
        });
    let default_fn: Option<acacia_node::DefaultFn> = Some(std::sync::Arc::new(|| {
        toml::Value::Table(toml::Table::new())
    }));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        render_descriptor("SkinnedMeshRenderer3D", "Skinned Mesh Renderer", Vec::new()),
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
}

pub fn register_billboard_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<BillboardRenderer>(
        "BillboardRenderer3D",
        render_descriptor(
            "BillboardRenderer3D",
            "Billboard Renderer",
            vec![
                asset_ref_field("material", "Material"),
                field("enabled", "Enabled", desc::FieldType::Bool),
                field("size", "Size", desc::FieldType::Vec2),
                field("sort_layer", "Sort Layer", desc::FieldType::U32),
                field("sort_order", "Sort Order", desc::FieldType::U32),
            ],
        ),
    );
}

pub fn register_particle_system_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<ParticleSystem>(
        "ParticleSystem3D",
        render_descriptor(
            "ParticleSystem3D",
            "Particle System",
            vec![
                asset_ref_field("material", "Material"),
                field("enabled", "Enabled", desc::FieldType::Bool),
                field("emitting", "Emitting", desc::FieldType::Bool),
                field("looping", "Looping", desc::FieldType::Bool),
                field("duration", "Duration", desc::FieldType::F32),
                field("max_particles", "Max Particles", desc::FieldType::U32),
                field("emission_rate", "Emission Rate", desc::FieldType::F32),
                field("start_lifetime", "Start Lifetime", desc::FieldType::F32),
                field("start_speed", "Start Speed", desc::FieldType::F32),
                field("start_size", "Start Size", desc::FieldType::Vec2),
                field("gravity", "Gravity", desc::FieldType::Vec3),
                field("sort_layer", "Sort Layer", desc::FieldType::U32),
                field("sort_order", "Sort Order", desc::FieldType::U32),
                field("seed", "Seed", desc::FieldType::U32),
            ],
        ),
    );
}

pub fn register_directional_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<DirectionalLight>(
        "DirectionalLight3D",
        render_descriptor(
            "DirectionalLight3D",
            "Directional Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

pub fn register_point_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<PointLight>(
        "PointLight3D",
        render_descriptor(
            "PointLight3D",
            "Point Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

pub fn register_spot_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_with_default_component_descriptor::<SpotLight>(
        "SpotLight3D",
        render_descriptor(
            "SpotLight3D",
            "Spot Light",
            vec![
                field("color", "Color", desc::FieldType::Color),
                field("intensity", "Intensity", desc::FieldType::F32),
                field("range", "Range", desc::FieldType::F32),
                field("inner_angle", "Inner Angle", desc::FieldType::F32),
                field("outer_angle", "Outer Angle", desc::FieldType::F32),
                field("enabled", "Enabled", desc::FieldType::Bool),
            ],
        ),
    );
}

fn render_descriptor(
    name: &'static str,
    display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(format!("acacia.render.{name}")).unwrap(),
        name,
        display_name,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
    );
    descriptor.fields = fields;
    descriptor
}

fn field(
    name: &'static str,
    display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, display_name, ty)
}

fn asset_ref_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::AssetRef { asset_type: None },
    )
}
