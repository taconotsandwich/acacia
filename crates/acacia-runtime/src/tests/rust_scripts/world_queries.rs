use std::sync::Mutex;

use acacia_ecs::{ActivityPolicy, Children, Entity, Name, Parent, TagMatch, TagQuery, TagQueryMode, TagRegistry};
use acacia_script_fields::PendingScriptFields;
use acacia_script_rs::script::{NodePath, ScriptCtx, Update, World, script};

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

/// What the surveyor saw on its first update.
#[derive(Debug, Default, PartialEq)]
struct Survey {
    roots: Vec<Entity>,
    by_name: Option<Entity>,
    by_path: Option<Entity>,
    tagged: Vec<Entity>,
}

static SURVEY: Mutex<Option<Survey>> = Mutex::new(None);

/// An exclusive script that runs every world-wide node query once.
#[script]
#[derive(Clone, Default)]
struct WorldSurveyor {
    done: bool,
}

impl Update for WorldSurveyor {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        if self.done {
            return;
        }
        self.done = true;
        let query = {
            let registry = ctx
                .resource::<TagRegistry>()
                .expect("the host exposes the tag registry");
            TagQuery::from_names(&registry, ["Enemy"], TagQueryMode::Any, TagMatch::Descendants).expect("known tag")
        };
        *SURVEY.lock().unwrap() = Some(Survey {
            roots: World::roots(ctx),
            by_name: World::find_by_name(ctx, "Boss", ActivityPolicy::Active),
            by_path: World::get_node(ctx, &NodePath::new("Arena/Boss").unwrap()),
            tagged: World::find_tags(ctx, &query, ActivityPolicy::Active),
        });
    }
}

/// The world-wide queries reach the host's node graph and tag registry
/// through the wired seams: roots, a name search, an absolute path and a tag
/// search all agree with what the test built. The nodes are marked through
/// acacia-node, so the marker name the queries look up is the one it
/// registers, and a named, tagged entity it never marked is no node.
#[test]
fn world_queries_reach_the_host_node_graph() {
    *SURVEY.lock().unwrap() = None;
    let mut app = fixture_app();
    app.world
        .insert_resource(TagRegistry::new(["Enemy", "Enemy.Boss"]).expect("valid tags"));
    wire_native_rust_scripts(&mut app).expect("the tag registry resolves on the resource allowlist");
    PendingScriptFields::register(&mut app.world);

    app.world.register_component::<Name>("Name");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    let raw = app.world.spawn();
    let arena = app.world.spawn();
    let boss = app.world.spawn();
    app.world.add_component(raw, Name("Boss".to_owned()));
    app.world.add_component(arena, Name("Arena".to_owned()));
    app.world.add_component(boss, Name("Boss".to_owned()));
    app.world.set_parent(boss, arena);
    app.world.set_tags(raw, ["Enemy"]).expect("known tag");
    app.world.set_tags(boss, ["Enemy.Boss"]).expect("known tag");
    acacia_node::mark_node_entities(&mut app.world, &[arena, boss]);
    author(&mut app, "acacia_runtime::WorldSurveyor", &[]);
    run_native_boot_attach(&mut app).expect("the surveyor attaches");

    app.run_once();

    let survey = SURVEY.lock().unwrap().take().expect("the surveyor ran");
    assert!(survey.roots.contains(&arena), "the arena is a root");
    assert!(!survey.roots.contains(&boss), "a child is not a root");
    assert!(!survey.roots.contains(&raw), "an unmarked entity is not a root");
    assert_eq!(survey.by_name, Some(boss));
    assert_eq!(survey.by_path, Some(boss));
    assert_eq!(survey.tagged, vec![boss]);
}
