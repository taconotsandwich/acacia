// A component group (a parent type such as `ParticleSystem3D`) stands in for
// its members in references, but is not a component: a node file that names
// one fails with the members to add instead.

#[cfg(feature = "dimension-3d")]
mod component_groups {
    use super::*;
    use acacia_api_desc::{ComponentDescriptor, ComponentDimension, DescriptorKey};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
    struct Walker {
        speed: f32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
    struct Flyer {
        speed: f32,
    }

    fn group() -> DescriptorKey {
        DescriptorKey::new("acacia.test.Mover").unwrap()
    }

    fn member(key: &str, name: &'static str) -> ComponentDescriptor {
        ComponentDescriptor::new(DescriptorKey::new(key).unwrap(), name, ComponentDimension::Any)
            .in_group(group())
    }

    fn registry() -> NodeComponentRegistry {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_component_descriptor::<Walker>(
            "Walker",
            member("acacia.test.Walker", "Walker"),
        );
        registry.register_with_component_descriptor::<Flyer>(
            "Flyer",
            member("acacia.test.Flyer", "Flyer"),
        );
        registry
    }

    fn node_naming(component: &str, body: &str) -> String {
        format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Group Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{component}"]
{body}
"#
        )
    }

    #[test]
    fn a_node_naming_a_group_fails_with_its_members() {
        let registry = registry();
        let id = group().descriptor_id().to_string();
        for (component, body) in [
            ("acacia.test.Mover", "speed = 1.0"),
            ("Mover", "speed = 1.0"),
            (id.as_str(), "fields = {}"),
        ] {
            let mut world = setup_world();
            world.register_component::<Walker>("Walker");
            world.register_component::<Flyer>("Flyer");
            let result = load_node(&mut world, &registry, &node_naming(component, body));
            match result {
                Err(error @ NodeError::ComponentGroup { .. }) => assert_eq!(
                    error.to_string(),
                    "'acacia.test.Mover' is a group of components, not a component; \
                     add one of Flyer or Walker",
                    "{component}"
                ),
                other => panic!("{component}: expected a group error, got {other:?}"),
            }
            assert_eq!(world.alive_count(), 0);
        }
    }

    #[test]
    fn a_group_is_satisfied_by_any_member() {
        let registry = registry();
        assert_eq!(registry.group_members(&group()), ["Flyer", "Walker"]);
        assert_eq!(
            registry.group_by_descriptor_id(group().descriptor_id()),
            Some(&group())
        );
        assert!(registry
            .group_members(&DescriptorKey::new("acacia.test.Walker").unwrap())
            .is_empty());

        let mut world = setup_world();
        world.register_component::<Walker>("Walker");
        world.register_component::<Flyer>("Flyer");
        let walker = world.spawn();
        world.add_component(walker, Walker { speed: 1.0 });
        let bare = world.spawn();

        let walker_key = DescriptorKey::new("acacia.test.Walker").unwrap();
        let flyer_key = DescriptorKey::new("acacia.test.Flyer").unwrap();
        assert!(registry.has_component_or_member(&world, walker, &group()));
        assert!(registry.has_component_or_member(&world, walker, &walker_key));
        assert!(!registry.has_component_or_member(&world, walker, &flyer_key));
        assert!(!registry.has_component_or_member(&world, bare, &group()));
    }

    #[test]
    fn registering_a_member_again_keeps_one_membership() {
        let mut registry = registry();
        registry.register_with_component_descriptor::<Walker>(
            "Walker",
            member("acacia.test.Walker", "Walker"),
        );
        assert_eq!(registry.group_members(&group()), ["Flyer", "Walker"]);

        registry.register_with_component_descriptor::<Walker>(
            "Walker",
            ComponentDescriptor::new(
                DescriptorKey::new("acacia.test.Walker").unwrap(),
                "Walker",
                ComponentDimension::Any,
            ),
        );
        assert_eq!(registry.group_members(&group()), ["Flyer"]);
    }
}
