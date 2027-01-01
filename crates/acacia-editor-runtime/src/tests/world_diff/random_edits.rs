//! What the editor receives is what comparing the whole world finds, after
//! any sequence of edits a game makes.

use acacia_api_desc::FieldType;
use acacia_binary::{Table, Value};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::tags::Name;
use acacia_ecs::{Children, Parent, World};
use acacia_editor_play::{PlayWorldMirror, PlayWorldTracker, PlayWorldView};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, is_node_entity, load_node_file_into_world};
use acacia_script_fields::PendingScriptFields;

use super::*;

/// A component with a field and an enable bit.
#[derive(Clone, acacia_ecs::Component)]
#[component(enableable)]
struct Gauge {
    value: i64,
}

fn register_gauge(world: &mut World) {
    world.register_component::<Gauge>("Gauge");
    PendingScriptFields::register(world);
    let mut registration = NodeComponentDescriptor::new(
        "Gauge",
        ComponentTypeId::of::<Gauge>(),
        Arc::new(|world, entity, _| {
            world.add_component(entity, Gauge { value: 0 });
            Ok(())
        }),
        Vec::new(),
    )
    .with_authoring(
        Arc::new(|world, entity| {
            Ok(world.get_component::<Gauge>(entity).map(|gauge| {
                let mut fields = Table::new();
                fields.insert("value".to_owned(), Value::Integer(gauge.value));
                Value::Table(fields)
            }))
        }),
        None,
    );
    registration
        .component_descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("value", "Value", FieldType::I64));
    world
        .resource_mut::<NodeComponentRegistry>()
        .register_custom(registration);
}

/// SplitMix64.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % bound as u64) as usize
    }

    fn coin(&mut self) -> bool {
        self.below(2) == 0
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.below(from.len())])
    }
}

/// A game in Play, the editor's mirror of it, and the tracker that compares
/// the whole world each time.
struct Compared {
    backend: RuntimePlayBackend,
    whole: PlayWorldTracker,
    mirror: PlayWorldMirror,
    view: PlayWorldView,
    loaded: Vec<Entity>,
    partial_answers: usize,
    refusals: Vec<String>,
}

impl Compared {
    fn start() -> Self {
        let mut compared = Self {
            backend: RuntimePlayBackend::new(&[]),
            whole: PlayWorldTracker::default(),
            mirror: PlayWorldMirror::default(),
            view: PlayWorldView::default(),
            loaded: Vec::new(),
            partial_answers: 0,
            refusals: Vec::new(),
        };
        compared.play_again();
        compared
    }

    /// Start the game over. The editor still holds the world of the last one.
    fn play_again(&mut self) {
        self.backend = entered(&two_root_world());
        self.whole = PlayWorldTracker::default();
        self.loaded.clear();
        register_gauge(live_world(&mut self.backend));
    }

    fn ask(&mut self, since: u64, step: &str) {
        let query = PlayWorldQuery { since, view: self.view };
        let whole = self
            .backend
            .snapshot()
            .map(|world| self.whole.diff(query, world.nodes, None));
        let sent = self.backend.snapshot_since(query);
        match (sent, whole) {
            (Ok(sent), Ok(whole)) => {
                assert_eq!(sent, whole, "{step}");
                self.partial_answers += usize::from(!sent.reset);
                self.mirror.apply(sent);
            }
            (Err(sent), Err(whole)) => {
                assert_eq!(sent.to_string(), whole.to_string(), "{step}");
                self.refusals.push(sent.to_string());
            }
            (sent, whole) => panic!("{step}: sent {sent:?}, the whole world answers {whole:?}"),
        }
    }

    fn edit(&mut self, random: &mut Random) -> &'static str {
        let world = live_world(&mut self.backend);
        let nodes: Vec<Entity> = world
            .entities()
            .filter(|&entity| is_node_entity(world, entity))
            .collect();
        let Some(node) = random.pick(&nodes) else {
            let node = create_node(world, NodeDimension::General);
            world.assign_id(node);
            return "spawn into an empty world";
        };
        let other = random.pick(&nodes).unwrap_or(node);
        match random.below(18) {
            0 | 1 => {
                let dimension = random
                    .pick(&[NodeDimension::General, NodeDimension::D2, NodeDimension::D3])
                    .unwrap_or(NodeDimension::General);
                let spawned = create_node(world, dimension);
                if random.coin() {
                    world.set_parent(spawned, node);
                }
                if random.below(4) != 0 {
                    world.assign_id(spawned);
                }
                "spawn"
            }
            2 => {
                world.despawn(node);
                "despawn"
            }
            3 | 4 => {
                if world.validate_parent_assignment(node, other).is_ok() {
                    world.set_parent(node, other);
                }
                "reparent"
            }
            5 => {
                world.remove_parent(node);
                "take off the parent"
            }
            6 => {
                let parent = world.get_component::<Parent>(node).map(|parent| parent.0);
                if let Some(parent) = parent
                    && let Some(mut children) = world.get_component_mut::<Children>(parent)
                {
                    children.0.rotate_left(1);
                }
                "reorder"
            }
            7 => {
                world.insert(node, Name(format!("Name {}", random.below(4))));
                "rename"
            }
            8 | 9 => {
                world.set_active(node, random.coin());
                "enable or disable a node"
            }
            10 => {
                world.insert(node, Gauge { value: 1 });
                "add a component"
            }
            11 => {
                world.remove_component::<Gauge>(node);
                "remove a component"
            }
            12 => {
                world.remove_component::<Gauge>(node);
                world.insert(node, Gauge { value: 2 });
                world.set_component_enabled::<Gauge>(node, random.coin());
                "put a component back"
            }
            13 => {
                world.set_component_enabled::<Gauge>(node, random.coin());
                "enable or disable a component"
            }
            14 => {
                if let Some(mut gauge) = world.get_component_mut::<Gauge>(node) {
                    gauge.value += 1;
                }
                "edit a component"
            }
            15 => {
                if let Some(mut transform) = world.get_component_mut::<Transform3D>(node) {
                    let position = transform.local_position().to_glam() + glam::Vec3::X;
                    transform.set_local_position(position.to_script());
                }
                "move"
            }
            16 => {
                edit_script(world, node, random);
                "edit a script"
            }
            _ => {
                if self.loaded.is_empty() {
                    self.loaded = load_node_file_into_world(world, &two_root_world())
                        .expect("the scene loads")
                        .all_entities;
                    return "load a scene";
                }
                for entity in self.loaded.drain(..) {
                    if world.is_alive(entity) {
                        world.despawn(entity);
                    }
                }
                "unload a scene"
            }
        }
    }
}

/// Add a script to `node`, write its field, flip its enable bit or take it
/// off.
fn edit_script(world: &mut World, node: Entity, random: &mut Random) {
    let mut fields = Table::new();
    fields.insert("speed".to_owned(), Value::Integer(random.below(3) as i64));
    let bytes = acacia_binary::binary_value::encode_table(&fields).expect("the fields encode");
    if world.get_component::<PendingScriptFields>(node).is_none() {
        world.add_component(node, PendingScriptFields::default());
    }
    if random.below(4) == 0 {
        world.remove_component::<PendingScriptFields>(node);
        return;
    }
    let name = random.pick(&["Walker", "Runner"]).unwrap_or("Walker").to_owned();
    world
        .get_component_mut::<PendingScriptFields>(node)
        .expect("the node waits for its scripts")
        .insert_authored_fields_with_enabled(name, bytes, random.coin());
}

#[test]
fn random_edits_send_what_a_comparison_of_the_whole_world_finds() {
    let mut partial_answers = 0;
    let mut refusals = Vec::new();
    for seed in 0..12 {
        let mut random = Random(seed);
        let mut compared = Compared::start();
        compared.ask(0, "the first answer");
        for step in 0..150 {
            let mut done = Vec::new();
            for _ in 0..random.below(4) {
                done.push(compared.edit(&mut random));
            }
            match random.below(24) {
                0 => {
                    compared.play_again();
                    done.push("play again");
                }
                1 | 2 => {
                    compared.backend.step(1).expect("the frame runs");
                    done.push("step");
                }
                3..=6 => {
                    let nodes = compared.mirror.nodes();
                    compared.view.inspect = (!nodes.is_empty()).then(|| nodes[random.below(nodes.len())].id);
                    done.push("inspect another node");
                }
                _ => {}
            }
            let held = compared.mirror.revision();
            let since = if random.below(20) == 0 {
                held.saturating_sub(1)
            } else {
                held
            };
            compared.ask(
                since,
                &format!("seed {seed}, step {step}, since {since} of {held}: {done:?}"),
            );
        }
        partial_answers += compared.partial_answers;
        refusals.append(&mut compared.refusals);
    }
    assert!(
        partial_answers > 1_000,
        "only {partial_answers} answers were not the whole world, {} were refused, the last for: {:?}",
        refusals.len(),
        refusals.last()
    );
}

/// The entered file unloads through the engine's own unload, which leaves the
/// nodes the game made.
#[test]
fn an_unloaded_file_sends_what_a_comparison_of_the_whole_world_finds() {
    let mut compared = Compared::start();
    let world = live_world(&mut compared.backend);
    let kept = create_node(world, NodeDimension::General);
    world.assign_id(kept);
    compared.ask(0, "the first answer");
    assert_eq!(compared.mirror.nodes().len(), 3);

    let file = compared.backend.snapshot().unwrap().header.id;
    assert!(acacia_node::unload_node(live_world(&mut compared.backend), file));
    compared.backend.step(1).unwrap();
    compared.ask(compared.mirror.revision(), "unloaded");

    assert_eq!(compared.mirror.nodes().len(), 1, "only the game's own node is left");
}

/// A request that fails leaves the editor where it was, and the next one
/// finds everything since.
#[test]
fn a_change_made_while_the_world_could_not_be_saved_is_sent_afterwards() {
    let mut compared = Compared::start();
    compared.ask(0, "the first answer");
    let world = live_world(&mut compared.backend);
    let nodes: Vec<Entity> = world
        .entities()
        .filter(|&entity| is_node_entity(world, entity))
        .collect();
    world.insert(nodes[1], Name("renamed".into()));
    world.insert(nodes[0], NodeDimension::General);
    compared.ask(1, "a general node with a transform");
    assert_eq!(compared.mirror.revision(), 1, "the request failed");

    live_world(&mut compared.backend).insert(nodes[0], NodeDimension::D3);
    compared.ask(1, "the node is whole again");

    assert_eq!(compared.partial_answers, 1);
    assert!(
        compared
            .mirror
            .nodes()
            .iter()
            .any(|node| node.name.as_ref() == "renamed")
    );
}
