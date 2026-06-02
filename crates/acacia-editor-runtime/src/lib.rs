//! Live-engine play backend for the headless editor.
//!
//! Implements [`acacia_editor::play::PlayModeBackend`] by owning a windowless
//! [`acacia_app::App`] with simulation plugins (no window, no render). Loading a
//! scene, ticking frames, and reading state back all run against a real ECS
//! world, so an agent driving the editor host can verify that edits actually
//! behave at runtime — not just that they were recorded.
//!
//! ## Determinism
//!
//! Physics steps at a fixed internal timestep (`PhysicsConfig::fixed_timestep`),
//! and with no `FixedTimestep` resource installed the scheduler runs the
//! `FixedUpdate` phase exactly once per frame (see
//! `acacia_ecs::schedule::Schedule::run_fixed_update`). One [`step`](PlayModeBackend::step)
//! call therefore advances the simulation by one fixed tick, independent of
//! wall-clock time, so repeated runs of the same scene produce identical
//! results.
//!
//! ## Scope
//!
//! This is the Rust-simulation tier: transforms and physics. C# script
//! execution (which requires booting CoreCLR) layers on top in a later phase by
//! adding the scripting plugin and managed dispatcher to [`build_app`].

use std::path::Path;

use acacia_api_desc::DescriptorId;
use acacia_app::App;
use acacia_core::Entity;
use acacia_editor::play::{PlayError, PlayLog, PlayLogLevel, PlayModeBackend, PlayStepResult};
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{
    load_node_file_into_world, save_world_node, NodeComponentRegistry, NodeFile, NodePlugin,
};
use acacia_physics::PhysicsPlugin;
use uuid::Uuid;

/// A [`PlayModeBackend`] backed by a live headless engine `App`.
#[derive(Default)]
pub struct RuntimePlayBackend {
    session: Option<PlaySession>,
}

/// One active play session: the live world plus the identity needed to read it
/// back into a [`NodeFile`].
struct PlaySession {
    app: App,
    node_id: Uuid,
    node_name: String,
    entities: Vec<Entity>,
    /// Frames advanced since `enter`, monotonic.
    frame: u64,
}

impl std::fmt::Debug for RuntimePlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimePlayBackend")
            .field("active", &self.session.is_some())
            .finish()
    }
}

impl RuntimePlayBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build the simulation `App`: a windowless world with the node runtime and
    /// physics. No `FixedTimestep` resource is installed, so `FixedUpdate` runs
    /// once per frame for deterministic stepping.
    fn build_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(PhysicsPlugin);
        app
    }
}

impl PlayModeBackend for RuntimePlayBackend {
    fn enter(
        &mut self,
        scene: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        if self.session.is_some() {
            return Err(PlayError::AlreadyActive);
        }
        let mut app = Self::build_app();

        // Translate the editor's authoring scene (components keyed by name) into
        // the canonical descriptor-id form the runtime loader expects, using the
        // descriptors the plugins registered. Already-canonical scenes pass
        // through unchanged.
        let (canonical, mut logs) = {
            let registry = app
                .world
                .get_resource::<NodeComponentRegistry>()
                .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
            canonicalize_scene(scene, registry)
        };

        let load = load_node_file_into_world(&mut app.world, &canonical)
            .map_err(|err| PlayError::backend(format!("scene load failed: {err}")))?;

        let entity_count = load.all_entities.len();
        logs.push(PlayLog::info(format!(
            "Entered play mode: loaded {entity_count} entit{}.",
            if entity_count == 1 { "y" } else { "ies" }
        )));
        self.session = Some(PlaySession {
            app,
            node_id: load.node_id,
            node_name: load.node_name,
            entities: load.all_entities,
            frame: 0,
        });

        Ok(PlayStepResult { frame: 0, logs })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        for _ in 0..frames {
            session.app.update();
            session.frame += 1;
        }
        Ok(PlayStepResult {
            frame: session.frame,
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.session = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        save_world_node(
            &session.app.world,
            session.node_id,
            &session.node_name,
            &session.entities,
        )
        .map_err(|err| PlayError::backend(format!("world snapshot failed: {err}")))
    }

    fn is_active(&self) -> bool {
        self.session.is_some()
    }
}

/// Rewrite an authoring [`NodeFile`] so its component tables are keyed by
/// descriptor id (the canonical form `load_node_file_into_world` consumes).
///
/// The editor stores components keyed by type name with plain field tables;
/// the runtime stores them keyed by descriptor id with an encoded payload. For
/// each named component we look up its descriptor in the live registry and
/// re-encode. Components whose key already parses as a descriptor id are passed
/// through (the scene is already canonical). Unknown component names — those
/// whose plugin is not loaded in this play tier — are dropped with a warning
/// rather than failing the whole load. C# scripts are not executed in this tier,
/// so they are dropped with a warning too.
fn canonicalize_scene(
    scene: &NodeFile,
    registry: &NodeComponentRegistry,
) -> (NodeFile, Vec<PlayLog>) {
    let mut logs = Vec::new();
    let mut out = scene.clone();
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            match registry.get_by_name(name) {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => logs.push(PlayLog::new(
                            PlayLogLevel::Warn,
                            format!("Skipped component '{name}' on '{}': {err}", node.name),
                            "play",
                        )),
                    }
                }
                None => logs.push(PlayLog::new(
                    PlayLogLevel::Warn,
                    format!(
                        "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                        node.name
                    ),
                    "play",
                )),
            }
        }
        node.components = canonical;

        if !node.scripts.is_empty() {
            logs.push(PlayLog::new(
                PlayLogLevel::Warn,
                format!(
                    "Scripts on '{}' are not executed in this play tier.",
                    node.name
                ),
                "play",
            ));
            node.scripts = toml::Table::new();
        }
    }
    (out, logs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::LocalTransform3D;
    use acacia_node::create_node;
    use acacia_physics::{Collider, Rigidbody3D};

    /// Build a valid one-node scene with a dynamic body dropped from `start_y`,
    /// by spawning into a temp world and serializing it. Going through
    /// `save_world_node` guarantees the `NodeFile` uses the exact on-disk schema
    /// (component descriptor keys + payload wrapping) rather than hand-authored
    /// TOML.
    fn falling_body_scene(start_y: f32) -> NodeFile {
        let mut app = RuntimePlayBackend::build_app();
        let entity = create_node(&mut app.world);
        app.world.assign_id(entity);
        app.world.add_component(entity, Rigidbody3D::default());
        app.world.add_component(entity, Collider::sphere(0.5));
        if let Some(transform) = app.world.get_component_mut::<LocalTransform3D>(entity) {
            transform.position.y = start_y;
        }
        save_world_node(&app.world, Uuid::new_v4(), "FallingScene", &[entity])
            .expect("scene should serialize")
    }

    fn body_y(scene: &NodeFile) -> f32 {
        scene.nodes[0].transform_3d.position[1]
    }

    #[test]
    fn enter_loads_scene_and_reports_logs() {
        let scene = falling_body_scene(10.0);
        let mut backend = RuntimePlayBackend::new();

        let result = backend.enter(&scene, Path::new(".")).unwrap();
        assert!(backend.is_active());
        assert_eq!(result.frame, 0);
        assert!(result.logs.iter().any(|log| log.message.contains("loaded")));

        // The freshly loaded world reads back at the authored height.
        let readback = backend.snapshot().unwrap();
        assert!((body_y(&readback) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn stepping_advances_simulation_observably() {
        let scene = falling_body_scene(10.0);
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&scene, Path::new(".")).unwrap();

        let stepped = backend.step(60).unwrap();
        assert_eq!(stepped.frame, 60);

        let after = backend.snapshot().unwrap();
        assert!(
            body_y(&after) < 10.0,
            "body should have fallen under gravity after 60 steps, y = {}",
            body_y(&after)
        );
    }

    #[test]
    fn play_is_deterministic_across_runs() {
        let run = || {
            let scene = falling_body_scene(10.0);
            let mut backend = RuntimePlayBackend::new();
            backend.enter(&scene, Path::new(".")).unwrap();
            backend.step(120).unwrap();
            body_y(&backend.snapshot().unwrap())
        };

        let first = run();
        let second = run();
        assert!(
            (first - second).abs() < 1e-6,
            "identical scene + steps must yield identical state: {first} vs {second}"
        );
        // Sanity: the deterministic value is an actual fall, not the start.
        assert!(first < 10.0);
    }

    #[test]
    fn authoring_scene_drops_unknown_components_and_scripts_with_warnings() {
        use acacia_node::{NodeData, NodeHeader, NodeSettings, Transform3DData};

        let mut components = toml::Table::new();
        components.insert(
            "MadeUpComponent".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        let mut scripts = toml::Table::new();
        scripts.insert(
            "SomeScript".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        let scene = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "AuthoringScene".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Lonely".to_string(),
                order: 0,
                parent: None,
                transform_3d: Transform3DData::default(),
                transform_2d: None,
                components,
                scripts,
                instance: None,
                overrides: None,
            }],
        };

        let mut backend = RuntimePlayBackend::new();
        let result = backend.enter(&scene, Path::new(".")).unwrap();

        assert!(result
            .logs
            .iter()
            .any(|log| log.message.contains("MadeUpComponent")));
        assert!(result
            .logs
            .iter()
            .any(|log| log.message.contains("Scripts on 'Lonely'")));

        // Despite the dropped component/script, the node still loads and reads back.
        let snapshot = backend.snapshot().unwrap();
        assert_eq!(snapshot.nodes.len(), 1);
    }

    #[test]
    fn double_enter_and_inactive_calls_error() {
        let scene = falling_body_scene(5.0);
        let mut backend = RuntimePlayBackend::new();

        // step/snapshot before enter are errors.
        assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
        assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));

        backend.enter(&scene, Path::new(".")).unwrap();
        assert!(matches!(
            backend.enter(&scene, Path::new(".")),
            Err(PlayError::AlreadyActive)
        ));

        backend.exit().unwrap();
        assert!(!backend.is_active());
        assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
    }
}
