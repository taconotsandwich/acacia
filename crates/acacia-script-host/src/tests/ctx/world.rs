use super::*;
use crate::test_support::mark_nodes;
use crate::{ctx::World as NodeWorld, mask::Callback, reference::NodePath};
use acacia_ecs::{Access, TagMatch, TagQuery, TagQueryMode, TagRegistry, Tags};

// ---- find_by_name ----------------------------------------------------------

#[test]
fn find_by_name_returns_the_lowest_index_match_or_none() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let first = world.spawn();
    let second = world.spawn();
    world.add_component(second, Name("twin".to_string()));
    world.add_component(first, Name("twin".to_string()));
    world.set_parent(first, root);
    mark_nodes(&mut world, &[root, first, second]);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(root, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(
        NodeWorld::find_by_name(&ctx, "twin", ActivityPolicy::Active),
        Some(first)
    );
    assert_eq!(NodeWorld::find_by_name(&ctx, "nope", ActivityPolicy::Active), None);
}

#[test]
fn find_by_name_skips_inactive_nodes_unless_included() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let hidden = world.spawn();
    let shown = world.spawn();
    let parent = world.spawn();
    let child = world.spawn();
    world.add_component(hidden, Name("beacon".to_string()));
    world.add_component(shown, Name("beacon".to_string()));
    world.add_component(child, Name("child".to_string()));
    world.set_parent(child, parent);
    world.set_active(hidden, false);
    world.set_active(parent, false);
    mark_nodes(&mut world, &[root, hidden, shown, parent, child]);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(root, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(
        NodeWorld::find_by_name(&ctx, "beacon", ActivityPolicy::Active),
        Some(shown)
    );
    assert_eq!(
        NodeWorld::find_by_name(&ctx, "beacon", ActivityPolicy::IncludeInactive),
        Some(hidden)
    );
    assert_eq!(NodeWorld::find_by_name(&ctx, "child", ActivityPolicy::Active), None);
    assert_eq!(
        NodeWorld::find_by_name(&ctx, "child", ActivityPolicy::IncludeInactive),
        Some(child)
    );
}

// ---- roots -----------------------------------------------------------------

#[test]
fn roots_are_parentless_nodes_in_index_order() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let raw = world.spawn();
    let second_root = world.spawn();
    let first_root = world.spawn();
    let child = world.spawn();
    world.add_component(second_root, Name("B".to_string()));
    world.add_component(child, Name("Child".to_string()));
    world.set_parent(child, first_root);
    world.set_active(second_root, false);
    mark_nodes(&mut world, &[second_root, first_root, child]);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(raw, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(
        NodeWorld::roots(&ctx),
        vec![second_root, first_root],
        "an inactive or unnamed node without a parent is a root; a raw entity and a child are not"
    );
}

#[test]
fn the_world_has_no_nodes_until_one_is_marked() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");
    let entity = world.spawn();
    world.add_component(entity, Name("Raw".to_string()));
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert!(NodeWorld::roots(&ctx).is_empty());
    assert_eq!(NodeWorld::find_by_name(&ctx, "Raw", ActivityPolicy::Active), None);
    assert_eq!(NodeWorld::get_node(&ctx, &NodePath::new("Raw").unwrap()), None);
}

// ---- get_node --------------------------------------------------------------

#[test]
fn get_node_resolves_absolute_paths_from_roots_and_rejects_self() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let child = world.spawn();
    let leaf = world.spawn();
    let non_root_same_name = world.spawn();

    world.add_component(root, Name("WorldRoot".to_string()));
    world.add_component(child, Name("Arm".to_string()));
    world.add_component(leaf, Name("Hand".to_string()));
    world.add_component(non_root_same_name, Name("OnlyChild".to_string()));
    world.set_parent(child, root);
    world.set_parent(leaf, child);
    world.set_parent(non_root_same_name, root);
    mark_nodes(&mut world, &[root, child, leaf, non_root_same_name]);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(leaf, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    let path = |value: &str| NodePath::new(value).unwrap();
    assert_eq!(NodeWorld::get_node(&ctx, &NodePath::THIS), None);
    assert_eq!(NodeWorld::get_node(&ctx, &path("WorldRoot")), Some(root));
    assert_eq!(NodeWorld::get_node(&ctx, &path("WorldRoot/Arm")), Some(child));
    assert_eq!(NodeWorld::get_node(&ctx, &path("WorldRoot/Arm/Hand")), Some(leaf));
    assert_eq!(NodeWorld::get_node(&ctx, &path("OnlyChild")), None);
    assert_eq!(NodeWorld::get_node(&ctx, &path("WorldRoot/Missing")), None);
    assert_eq!(NodeWorld::get_node(&ctx, &path("MissingRoot")), None);
}

// ---- find_tags -------------------------------------------------------------

/// A world with a tag registry, a tagged column, and three named nodes: one
/// tagged `Enemy`, one tagged `Enemy.Boss`, one untagged.
fn tagged_world() -> (World, [Entity; 3]) {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");
    world.register_component::<Tags>("Tags");
    let registry = TagRegistry::new(["Enemy", "Enemy.Boss"]).expect("valid tags");
    let grunt = world.spawn();
    let boss = world.spawn();
    let crate_box = world.spawn();
    world.add_component(grunt, Name("Grunt".to_string()));
    world.add_component(boss, Name("Boss".to_string()));
    world.add_component(crate_box, Name("Crate".to_string()));
    world.add_component(grunt, Tags::from_names(&registry, ["Enemy"]).expect("known tag"));
    world.add_component(boss, Tags::from_names(&registry, ["Enemy.Boss"]).expect("known tag"));
    world.insert_resource(registry);
    mark_nodes(&mut world, &[grunt, boss, crate_box]);
    (world, [grunt, boss, crate_box])
}

fn seams_exposing_tag_registry() -> ScriptSeams {
    let mut resources = crate::access::ResourceAccessRegistry::new();
    resources.register::<TagRegistry>();
    ScriptSeams::new(
        alloc::sync::Arc::new(resources),
        alloc::sync::Arc::new(crate::access::EventAccessRegistry::new()),
    )
}

fn query(world: &World, names: &[&str], mode: TagQueryMode, matching: TagMatch) -> TagQuery {
    let registry = world.resource::<TagRegistry>();
    TagQuery::from_names(&registry, names.iter().copied(), mode, matching).expect("known tags")
}

#[test]
fn find_tags_matches_exact_and_descendant_tags_in_index_order() {
    let (mut world, [grunt, boss, crate_box]) = tagged_world();
    let seams = seams_exposing_tag_registry();
    let exact = query(&world, &["Enemy"], TagQueryMode::Any, TagMatch::Exact);
    let family = query(&world, &["Enemy"], TagQueryMode::Any, TagMatch::Descendants);
    let untagged = query(&world, &["Enemy"], TagQueryMode::None, TagMatch::Descendants);
    world.set_active(grunt, false);

    let ctx = ScriptCtx::new(crate_box, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert_eq!(
        NodeWorld::find_tags(&ctx, &exact, ActivityPolicy::IncludeInactive),
        vec![grunt]
    );
    assert!(NodeWorld::find_tags(&ctx, &exact, ActivityPolicy::Active).is_empty());
    assert_eq!(
        NodeWorld::find_tags(&ctx, &family, ActivityPolicy::IncludeInactive),
        vec![grunt, boss]
    );
    assert_eq!(
        NodeWorld::find_tags(&ctx, &untagged, ActivityPolicy::Active),
        vec![crate_box],
        "a node without a Tags component matches as carrying no tags"
    );
}

#[test]
fn find_tags_is_empty_when_the_tag_registry_is_not_exposed() {
    let (world, [grunt, ..]) = tagged_world();
    let exact = query(&world, &["Enemy"], TagQueryMode::Any, TagMatch::Exact);
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(grunt, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert!(NodeWorld::find_tags(&ctx, &exact, ActivityPolicy::IncludeInactive).is_empty());
}

// ---- What counts as a node -------------------------------------------------

#[test]
fn a_named_entity_without_the_node_marker_is_not_a_node() {
    let (mut world, [grunt, boss, crate_box]) = tagged_world();
    let raw = world.spawn();
    world.add_component(raw, Name("Raw".to_string()));
    let tags = {
        let registry = world.resource::<TagRegistry>();
        Tags::from_names(&registry, ["Enemy"]).expect("known tag")
    };
    world.add_component(raw, tags);
    let family = query(&world, &["Enemy"], TagQueryMode::Any, TagMatch::Descendants);
    let seams = seams_exposing_tag_registry();
    let ctx = ScriptCtx::new(grunt, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(
        NodeWorld::roots(&ctx),
        vec![grunt, boss, crate_box],
        "a parentless named entity is not a root without the marker"
    );
    assert_eq!(
        NodeWorld::find_by_name(&ctx, "Raw", ActivityPolicy::IncludeInactive),
        None
    );
    assert_eq!(NodeWorld::get_node(&ctx, &NodePath::new("Raw").unwrap()), None);
    assert_eq!(
        NodeWorld::find_tags(&ctx, &family, ActivityPolicy::IncludeInactive),
        vec![grunt, boss]
    );
}

// ---- Declared access -------------------------------------------------------

fn declared<'w>(world: &'w World, access: &'w Access, seams: &'w ScriptSeams, node: Entity) -> ScriptCtx<'w> {
    ScriptCtx::new_declared(
        node,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(world),
        access,
        seams,
        "test::WorldReader",
        Callback::Update,
    )
}

#[test]
fn world_queries_work_under_declared_access() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let name_id = world.register_component::<Name>("Name");
    let parent_id = world.register_component::<Parent>("Parent");
    let children_id = world.register_component::<Children>("Children");

    let root = world.spawn();
    let child = world.spawn();
    world.add_component(root, Name("Root".to_string()));
    world.add_component(child, Name("Child".to_string()));
    world.set_parent(child, root);
    let marker_id = mark_nodes(&mut world, &[root, child]);

    let mut access = Access::new();
    access.add_component_read(marker_id);
    access.add_component_read(name_id);
    access.add_component_read(parent_id);
    access.add_component_read(children_id);

    let seams = ScriptSeams::default();
    let ctx = declared(&world, &access, &seams, root);

    assert_eq!(NodeWorld::roots(&ctx), vec![root]);
    assert_eq!(
        NodeWorld::find_by_name(&ctx, "Child", ActivityPolicy::Active),
        Some(child)
    );
    assert_eq!(
        NodeWorld::get_node(&ctx, &NodePath::new("Root/Child").unwrap()),
        Some(child)
    );
}

#[test]
#[should_panic(expected = "read component `NodeMarker`")]
fn world_queries_need_a_declared_node_marker_read() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let name_id = world.register_component::<Name>("Name");
    let root = world.spawn();
    world.add_component(root, Name("Root".to_string()));
    mark_nodes(&mut world, &[root]);

    let mut access = Access::new();
    access.add_component_read(name_id);
    let seams = ScriptSeams::default();
    let ctx = declared(&world, &access, &seams, root);
    let _ = NodeWorld::find_by_name(&ctx, "Root", ActivityPolicy::Active);
}

#[test]
#[should_panic(expected = "read component `Name`")]
fn find_by_name_needs_a_declared_name_read() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");
    let root = world.spawn();
    world.add_component(root, Name("Root".to_string()));
    let marker_id = mark_nodes(&mut world, &[root]);

    let mut access = Access::new();
    access.add_component_read(marker_id);
    let seams = ScriptSeams::default();
    let ctx = declared(&world, &access, &seams, root);
    let _ = NodeWorld::find_by_name(&ctx, "Root", ActivityPolicy::Active);
}

#[test]
#[should_panic(expected = "read component `Parent`")]
fn roots_need_a_declared_parent_read() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let root = world.spawn();
    let marker_id = mark_nodes(&mut world, &[root]);

    let mut access = Access::new();
    access.add_component_read(marker_id);
    let seams = ScriptSeams::default();
    let ctx = declared(&world, &access, &seams, root);
    let _ = NodeWorld::roots(&ctx);
}

#[test]
#[should_panic(expected = "read component `Children`")]
fn a_multi_segment_get_node_needs_a_declared_children_read() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let name_id = world.register_component::<Name>("Name");
    let parent_id = world.register_component::<Parent>("Parent");
    let root = world.spawn();
    world.add_component(root, Name("Root".to_string()));
    let marker_id = mark_nodes(&mut world, &[root]);

    let mut access = Access::new();
    access.add_component_read(marker_id);
    access.add_component_read(name_id);
    access.add_component_read(parent_id);
    let seams = ScriptSeams::default();
    let ctx = declared(&world, &access, &seams, root);
    let _ = NodeWorld::get_node(&ctx, &NodePath::new("Root/Child").unwrap());
}

#[test]
#[should_panic(expected = "read component `Tags`")]
fn find_tags_needs_a_declared_tags_read() {
    let (world, [grunt, ..]) = tagged_world();
    let exact = query(&world, &["Enemy"], TagQueryMode::Any, TagMatch::Exact);
    let marker_id = world
        .component_registry()
        .iter()
        .find(|info| info.name == "NodeMarker")
        .unwrap()
        .type_id;
    let mut access = Access::new();
    access.add_component_read(marker_id);
    let seams = seams_exposing_tag_registry();
    let ctx = declared(&world, &access, &seams, grunt);
    let _ = NodeWorld::find_tags(&ctx, &exact, ActivityPolicy::Active);
}
