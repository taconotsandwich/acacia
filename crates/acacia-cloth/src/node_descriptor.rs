use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::ClothData;

pub fn register_cloth_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Cloth").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<ClothData>("Cloth", cloth_descriptor());
}

fn cloth_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.cloth.Cloth").unwrap(),
        "Cloth",
        "Cloth",
        desc::ComponentCategory::Custom("cloth".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = vec![
        // The geometry source comes first: without it the component has nothing
        // to simulate. Declaring it as an `AssetRef` is what makes the node
        // loader fetch the mesh as a dependency of the node -- the collector
        // reads the descriptor's field type, not the Rust one.
        field(
            "mesh",
            "Mesh",
            desc::FieldType::AssetRef { asset_type: None },
        ),
        field(
            "coefficients",
            "Coefficients",
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field("max_distance", "Max Distance", desc::FieldType::F32),
                        field(
                            "collision_sphere_distance",
                            "Collision Sphere Distance",
                            desc::FieldType::F32,
                        ),
                    ],
                }),
            },
        ),
        field(
            "stretch_stiffness",
            "Stretch Stiffness",
            desc::FieldType::F32,
        ),
        field("bend_stiffness", "Bend Stiffness", desc::FieldType::F32),
        field("damping", "Damping", desc::FieldType::F32),
        field(
            "external_acceleration",
            "External Acceleration",
            desc::FieldType::Vec3,
        ),
        field("use_gravity", "Use Gravity", desc::FieldType::Bool),
        field("gravity", "Gravity", desc::FieldType::Vec3),
        field("friction", "Friction", desc::FieldType::F32),
        field(
            "self_collision_distance",
            "Self Collision Distance",
            desc::FieldType::F32,
        ),
        field(
            "world_collision_distance",
            "World Collision Distance",
            desc::FieldType::F32,
        ),
        field("solver_frequency", "Solver Frequency", desc::FieldType::U32),
    ];
    descriptor
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::World;

    use crate::ClothData;

    fn cloth_table() -> acacia_binary::Table {
        acacia_binary::to_value(ClothData::default())
            .expect("ClothData serializes")
            .as_table()
            .expect("ClothData serializes as a table")
            .clone()
    }

    fn authored_cloth_table() -> acacia_binary::Table {
        let mut registry = NodeComponentRegistry::new();
        register_cloth_descriptor(&mut registry);
        let descriptor = registry.get_by_name("Cloth").unwrap();

        let mut table = cloth_table();
        table.retain(|name, _| {
            descriptor
                .component_descriptor
                .fields
                .iter()
                .any(|field| field.name == name.as_str())
        });
        table
    }

    fn deserialize(table: acacia_binary::Table) -> ClothData {
        let mut world = World::new();
        world.register_component::<ClothData>("Cloth");
        let mut registry = NodeComponentRegistry::new();
        register_cloth_descriptor(&mut registry);
        let descriptor = registry.get_by_name("Cloth").unwrap();

        let entity = world.spawn();
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .expect("authored Cloth deserializes");
        let cloth = world.get_component::<ClothData>(entity).unwrap().clone();
        cloth
    }

    #[test]
    fn mesh_is_an_asset_reference_the_node_loader_can_follow() {
        let mut registry = NodeComponentRegistry::new();
        register_cloth_descriptor(&mut registry);

        let descriptor = registry.get_by_name("Cloth").unwrap();
        let mesh = descriptor
            .component_descriptor
            .fields
            .iter()
            .find(|field| field.name == "mesh")
            .expect("Cloth declares a mesh source");
        assert_eq!(mesh.ty, desc::FieldType::AssetRef { asset_type: None });
    }

    #[test]
    fn an_authored_mesh_id_round_trips_as_an_asset_id_string() {
        let mesh = AssetId::new();
        let mut table = cloth_table();
        assert!(
            table.get("mesh").and_then(|value| value.as_str()).is_some(),
            "the mesh field must serialize as an asset id string"
        );
        table.insert(
            "mesh".to_string(),
            acacia_binary::Value::String(mesh.to_string()),
        );

        assert_eq!(deserialize(table).mesh, mesh);
    }

    #[test]
    fn authored_data_without_the_mesh_field_keeps_todays_behavior() {
        let mut table = cloth_table();
        table.remove("mesh");

        let cloth = deserialize(table);
        assert_eq!(cloth.mesh, AssetId::NIL);
        assert_eq!(cloth.generated_mesh, AssetId::NIL);
        assert!(cloth.particles.is_empty());
        assert_eq!(cloth.solver_frequency, 10);
        assert!(cloth.use_gravity);
    }

    #[test]
    fn authored_data_without_generated_geometry_deserializes() {
        let table = authored_cloth_table();
        assert!(!table.contains_key("particles"));
        assert!(!table.contains_key("stretch_constraints"));
        assert!(!table.contains_key("bend_constraints"));

        let cloth = deserialize(table);
        assert!(cloth.particles.is_empty());
        assert!(cloth.stretch_constraints.is_empty());
        assert!(cloth.bend_constraints.is_empty());
    }

    /// A document written before the contact fields were read carries exactly
    /// the values this asserts, so it must simulate as it always did: both
    /// passes off and no vertex carrying a collision sphere.
    #[test]
    fn authored_data_defaults_every_contact_field_to_off() {
        let cloth = deserialize(cloth_table());

        assert_eq!(cloth.friction, 0.0);
        assert_eq!(cloth.self_collision_distance, 0.0);
        assert!(cloth.coefficients.is_empty());
    }

    #[test]
    fn generated_geometry_never_reaches_the_authored_document() {
        let table = cloth_table();
        assert!(
            !table.contains_key("generated_mesh"),
            "derived generation bookkeeping must not be serialized"
        );
    }

    #[test]
    fn registers_cloth3d_once() {
        let mut registry = NodeComponentRegistry::new();
        register_cloth_descriptor(&mut registry);
        register_cloth_descriptor(&mut registry);

        let descriptor = registry
            .get_by_name("Cloth")
            .expect("Cloth descriptor is registered");
        assert_eq!(
            descriptor.component_descriptor.dimension,
            desc::ComponentDimension::Requires3D
        );
        assert!(descriptor
            .component_descriptor
            .fields
            .iter()
            .any(|field| field.name == "solver_frequency"));
    }
}
