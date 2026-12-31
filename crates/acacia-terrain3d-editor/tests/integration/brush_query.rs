//! Integration tests for `Acacia.Editor.Session.Terrain3D.Query` and
//! `Acacia.Editor.Session.Undo.AbortOperationScope` rollback over terrain tiles.

use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;

use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::session::{AssetCreation, EditorCommandStatus, EditorSession};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D, write_node_file};
use acacia_terrain3d_editor::create::{exact_default_flat_height, exact_stored_height};
use glam::{Quat, Vec3};
use uuid::Uuid;

const APPLY_BRUSH_API: &str = "Acacia.Editor.Session.Terrain3D.ApplyBrush";
const QUERY_API: &str = "Acacia.Editor.Session.Terrain3D.Query";
const BEGIN_SCOPE_API: &str = "Acacia.Editor.Session.Undo.BeginOperationScope";
const ABORT_SCOPE_API: &str = "Acacia.Editor.Session.Undo.AbortOperationScope";

struct QueryFixture {
    _dir: tempfile::TempDir,
    project_dir: PathBuf,
    session: EditorSession,
    terrain_node_id: String,
    plain_node_id: String,
}

impl QueryFixture {
    fn new(name: &str) -> Self {
        Self::with_transform_and_origin(name, None, TransformData3D::default(), [0.0, 0.0])
    }

    fn with_transform_and_origin(
        name: &str,
        parent_transform: Option<TransformData3D>,
        terrain_transform: TransformData3D,
        world_origin_xz: [f32; 2],
    ) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let project_dir = dir.path().join(name);
        let mut session = crate::open_terrain3d_session(&project_dir);

        let create_res = session.create_and_select_asset(AssetCreation::Template {
            kind: "terrain3d",
            template: "",
        });
        assert_eq!(
            create_res.status,
            EditorCommandStatus::Succeeded,
            "{}",
            create_res.message
        );
        let terrain_id: AssetId = session
            .assets()
            .iter()
            .find(|entry| entry.path == "assets/terrains/Terrain3D.acaciadata")
            .expect("terrain asset")
            .id
            .parse()
            .expect("terrain UUID");

        let mut nodes = Vec::new();
        let parent_id = parent_transform.map(|transform| {
            let id = Uuid::new_v4();
            nodes.push(NodeData {
                id,
                name: "Parent".into(),
                order: 0,
                parent: None,
                dimension: Some("3d".into()),
                transform_2d: None,
                transform_3d: Some(transform),
                components: Table::new(),
                scripts: Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            });
            id
        });

        let terrain_node_uuid = Uuid::new_v4();
        let mut terrain_table = Table::new();
        terrain_table.insert("TerrainData".into(), Value::String(terrain_id.to_string()));
        terrain_table.insert("WorldOriginX".into(), Value::Float(f64::from(world_origin_xz[0])));
        terrain_table.insert("WorldOriginZ".into(), Value::Float(f64::from(world_origin_xz[1])));
        let mut components = Table::new();
        components.insert("Terrain3D".into(), Value::Table(terrain_table));
        nodes.push(NodeData {
            id: terrain_node_uuid,
            name: "Terrain".into(),
            order: 0,
            parent: parent_id,
            dimension: Some("3d".into()),
            transform_2d: None,
            transform_3d: Some(terrain_transform),
            components,
            scripts: Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        });

        let plain_node_uuid = Uuid::new_v4();
        nodes.push(NodeData {
            id: plain_node_uuid,
            name: "Plain".into(),
            order: 1,
            parent: None,
            dimension: Some("3d".into()),
            transform_2d: None,
            transform_3d: Some(TransformData3D::default()),
            components: Table::new(),
            scripts: Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        });

        let world_path = project_dir.join("assets/worlds/main.acacia");
        std::fs::create_dir_all(world_path.parent().unwrap()).expect("worlds dir");
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "main".into(),
                format_version: NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes,
        };
        write_node_file(&world_path, &file).expect("write world");
        let open_res = session.open_world("assets/worlds/main.acacia");
        assert_eq!(open_res.status, EditorCommandStatus::Succeeded, "{}", open_res.message);

        Self {
            _dir: dir,
            project_dir,
            session,
            terrain_node_id: terrain_node_uuid.to_string(),
            plain_node_id: plain_node_uuid.to_string(),
        }
    }

    fn dispatch(&mut self, api: &str, args: BTreeMap<String, EditorHostValue>) -> EditorHostResponse {
        EditorHost::new().dispatch(
            &mut self.session,
            EditorHostRequest {
                api: api.to_owned(),
                arguments: args,
                target: None,
            },
        )
    }

    fn dispatch_through_session(&mut self, api: &str, args: BTreeMap<String, EditorHostValue>) -> EditorHostResponse {
        let request = EditorHostRequest {
            api: api.to_owned(),
            arguments: args,
            target: None,
        };
        let spec = acacia_editor_protocol::routes::route_spec(&request.api).expect("registered route spec");
        EditorHost::new().dispatch_spec_through_session(&mut self.session, spec, &request)
    }

    fn query_snapshot(&mut self, args: BTreeMap<String, EditorHostValue>) -> EditorHostResponse {
        self.dispatch(QUERY_API, args)
    }
}

fn vec3_val(v: [f32; 3]) -> EditorHostValue {
    EditorHostValue::List(vec![
        EditorHostValue::F64(f64::from(v[0])),
        EditorHostValue::F64(f64::from(v[1])),
        EditorHostValue::F64(f64::from(v[2])),
    ])
}

fn query_args(
    node: &str,
    origin: [f32; 3],
    direction: [f32; 3],
    max_distance: Option<f32>,
) -> BTreeMap<String, EditorHostValue> {
    let mut args = BTreeMap::new();
    args.insert("node".into(), EditorHostValue::String(node.to_owned()));
    args.insert("origin".into(), vec3_val(origin));
    args.insert("direction".into(), vec3_val(direction));
    if let Some(max_distance) = max_distance {
        args.insert("maxDistance".into(), EditorHostValue::F64(f64::from(max_distance)));
    }
    args
}

fn read_vec3(object: &BTreeMap<String, EditorHostValue>, key: &str) -> Vec3 {
    let EditorHostValue::List(items) = object.get(key).expect("vec3 field") else {
        panic!("expected list for '{key}'");
    };
    let f = |v: &EditorHostValue| match v {
        EditorHostValue::F64(n) => *n as f32,
        EditorHostValue::I64(n) => *n as f32,
        EditorHostValue::U64(n) => *n as f32,
        other => panic!("expected numeric entry in '{key}', got {other:?}"),
    };
    Vec3::new(f(&items[0]), f(&items[1]), f(&items[2]))
}

fn read_f32(object: &BTreeMap<String, EditorHostValue>, key: &str) -> f32 {
    match object.get(key).expect("f32 field") {
        EditorHostValue::F64(n) => *n as f32,
        EditorHostValue::I64(n) => *n as f32,
        EditorHostValue::U64(n) => *n as f32,
        other => panic!("expected number for '{key}', got {other:?}"),
    }
}

#[test]
fn query_route_hits_flat_and_sculpted_terrain_and_misses_outside() {
    let mut fx = QueryFixture::new("query-basic");
    let flat_y = exact_default_flat_height();

    let args = query_args(&fx.terrain_node_id, [20.0, 25.0, 20.0], [0.0, -1.0, 0.0], None);
    let snap_res = fx.query_snapshot(args.clone());
    assert!(snap_res.is_success(), "{:?}", snap_res.error);
    let disp_res = fx.dispatch_through_session(QUERY_API, args);
    assert!(disp_res.is_success(), "{:?}", disp_res.error);
    assert_eq!(snap_res.value, disp_res.value);

    let Some(EditorHostValue::Object(hit)) = snap_res.value else {
        panic!("expected hit object");
    };
    assert_eq!(hit.get("hit"), Some(&EditorHostValue::Bool(true)));
    let pos = read_vec3(&hit, "position");
    let normal = read_vec3(&hit, "normal");
    let dist = read_f32(&hit, "distance");
    let height = read_f32(&hit, "height");
    assert!((pos.x - 20.0).abs() < 1e-3 && (pos.z - 20.0).abs() < 1e-3);
    assert!((pos.y - flat_y).abs() < 1e-2, "pos={pos:?}, flat_y={flat_y}");
    assert!((height - flat_y).abs() < 1e-2);
    assert!((dist - (25.0 - flat_y)).abs() < 1e-2, "dist={dist}");
    assert!((normal - Vec3::Y).length() < 1e-3, "normal={normal:?}");

    // Raise a plateau at (20, 0, 20) to y = 12.0 and re-query.
    let mut brush_args = BTreeMap::new();
    brush_args.insert("node".into(), EditorHostValue::String(fx.terrain_node_id.clone()));
    brush_args.insert("operation".into(), EditorHostValue::String("setHeight".into()));
    brush_args.insert("position".into(), vec3_val([20.0, 0.0, 20.0]));
    brush_args.insert("radius".into(), EditorHostValue::F64(6.0));
    brush_args.insert("height".into(), EditorHostValue::F64(12.0));
    let brush_res = fx.dispatch(APPLY_BRUSH_API, brush_args);
    assert!(brush_res.is_success(), "{:?}", brush_res.error);

    let sculpted = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [20.0, 40.0, 20.0],
        [0.0, -1.0, 0.0],
        None,
    ));
    let Some(EditorHostValue::Object(hit2)) = sculpted.value else {
        panic!("expected sculpted hit");
    };
    assert_eq!(hit2.get("hit"), Some(&EditorHostValue::Bool(true)));
    let expected_y = exact_stored_height(12.0);
    assert!((read_f32(&hit2, "height") - expected_y).abs() < 1e-2);
    assert!((read_f32(&hit2, "distance") - (40.0 - expected_y)).abs() < 1e-2);

    // Ray pointing away or outside the terrain misses cleanly.
    let miss_up = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [20.0, 40.0, 20.0],
        [0.0, 1.0, 0.0],
        None,
    ));
    assert_eq!(
        miss_up.value,
        Some(EditorHostValue::Object(BTreeMap::from([(
            "hit".into(),
            EditorHostValue::Bool(false)
        )])))
    );
    let miss_outside = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [-50.0, 40.0, -50.0],
        [0.0, -1.0, 0.0],
        None,
    ));
    assert_eq!(
        miss_outside.value,
        Some(EditorHostValue::Object(BTreeMap::from([(
            "hit".into(),
            EditorHostValue::Bool(false)
        )])))
    );
}

#[test]
fn query_route_converts_moved_rotated_scaled_parented_terrain_and_world_origin() {
    let parent_rot = Quat::from_rotation_y(FRAC_PI_2);
    let parent = TransformData3D {
        position: [15.0, 2.0, -10.0],
        rotation: parent_rot.to_array(),
        scale: [1.0, 1.0, 1.0],
    };
    let terrain_local = TransformData3D {
        position: [4.0, 3.0, 6.0],
        rotation: Quat::IDENTITY.to_array(),
        scale: [2.0, 1.5, 2.0],
    };
    let origin_xz = [5.0_f32, -3.0_f32];
    let mut fx = QueryFixture::with_transform_and_origin(
        "query-transform",
        Some(parent.clone()),
        terrain_local.clone(),
        origin_xz,
    );

    // Compute world position corresponding to terrain-local (16, 0, 16).
    let parent_m = glam::Mat4::from_scale_rotation_translation(
        Vec3::from_array(parent.scale),
        parent_rot,
        Vec3::from_array(parent.position),
    );
    let child_m = glam::Mat4::from_scale_rotation_translation(
        Vec3::from_array(terrain_local.scale),
        Quat::IDENTITY,
        Vec3::from_array(terrain_local.position),
    );
    let world_m = parent_m * child_m;
    let target_world = world_m.transform_point3(Vec3::new(16.0 + origin_xz[0], 0.0, 16.0 + origin_xz[1]));

    let mut brush_args = BTreeMap::new();
    brush_args.insert("node".into(), EditorHostValue::String(fx.terrain_node_id.clone()));
    brush_args.insert("operation".into(), EditorHostValue::String("setHeight".into()));
    brush_args.insert("position".into(), vec3_val(target_world.to_array()));
    brush_args.insert("radius".into(), EditorHostValue::F64(8.0));
    brush_args.insert("height".into(), EditorHostValue::F64(20.0));
    let brush_res = fx.dispatch(APPLY_BRUSH_API, brush_args);
    assert!(brush_res.is_success(), "{:?}", brush_res.error);

    let ray_origin = [target_world.x, 60.0, target_world.z];
    let response = fx.query_snapshot(query_args(&fx.terrain_node_id, ray_origin, [0.0, -1.0, 0.0], None));
    assert!(response.is_success(), "{:?}", response.error);
    let Some(EditorHostValue::Object(hit)) = response.value else {
        panic!("expected hit object");
    };
    assert_eq!(hit.get("hit"), Some(&EditorHostValue::Bool(true)));
    let pos = read_vec3(&hit, "position");
    assert!((pos.x - target_world.x).abs() < 0.05 && (pos.z - target_world.z).abs() < 0.05);
    assert!((pos.y - 20.0).abs() < 0.05, "expected world y=20.0, got {pos:?}");
    assert!((read_f32(&hit, "distance") - 40.0).abs() < 0.05);
    assert!((read_vec3(&hit, "normal") - Vec3::Y).length() < 1e-2);
}

#[test]
fn query_route_ignores_holes_and_enforces_max_distance() {
    let mut fx = QueryFixture::new("query-holes");

    // Punch a hole around (20, 0, 20).
    let mut hole_args = BTreeMap::new();
    hole_args.insert("node".into(), EditorHostValue::String(fx.terrain_node_id.clone()));
    hole_args.insert("operation".into(), EditorHostValue::String("setHole".into()));
    hole_args.insert("position".into(), vec3_val([20.0, 0.0, 20.0]));
    hole_args.insert("radius".into(), EditorHostValue::F64(4.0));
    hole_args.insert("isHole".into(), EditorHostValue::Bool(true));
    assert!(fx.dispatch(APPLY_BRUSH_API, hole_args).is_success());

    let over_hole = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [20.0, 25.0, 20.0],
        [0.0, -1.0, 0.0],
        None,
    ));
    assert!(over_hole.is_success());
    assert_eq!(
        over_hole.value,
        Some(EditorHostValue::Object(BTreeMap::from([(
            "hit".into(),
            EditorHostValue::Bool(false)
        )]))),
        "a hole in the terrain must not report a hit"
    );

    // Clear the hole and confirm maxDistance cuts off short rays while longer rays hit.
    let mut clear_args = BTreeMap::new();
    clear_args.insert("node".into(), EditorHostValue::String(fx.terrain_node_id.clone()));
    clear_args.insert("operation".into(), EditorHostValue::String("setHole".into()));
    clear_args.insert("position".into(), vec3_val([20.0, 0.0, 20.0]));
    clear_args.insert("radius".into(), EditorHostValue::F64(4.0));
    clear_args.insert("isHole".into(), EditorHostValue::Bool(false));
    assert!(fx.dispatch(APPLY_BRUSH_API, clear_args).is_success());

    let too_short = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [20.0, 25.0, 20.0],
        [0.0, -1.0, 0.0],
        Some(10.0),
    ));
    assert_eq!(
        too_short.value,
        Some(EditorHostValue::Object(BTreeMap::from([(
            "hit".into(),
            EditorHostValue::Bool(false)
        )])))
    );

    let within_range = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [20.0, 25.0, 20.0],
        [0.0, -1.0, 0.0],
        Some(30.0),
    ));
    let Some(EditorHostValue::Object(hit)) = within_range.value else {
        panic!("expected hit within maxDistance");
    };
    assert_eq!(hit.get("hit"), Some(&EditorHostValue::Bool(true)));
}

#[test]
fn query_route_refuses_invalid_inputs_and_missing_terrain_component() {
    let mut fx = QueryFixture::new("query-errors");

    let zero_dir = fx.query_snapshot(query_args(&fx.terrain_node_id, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0], None));
    assert_eq!(
        zero_dir.error.as_ref().map(|e| e.kind),
        Some(EditorHostErrorKind::InvalidArguments)
    );

    let bad_dist = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [0.0, 10.0, 0.0],
        [0.0, -1.0, 0.0],
        Some(0.0),
    ));
    assert_eq!(
        bad_dist.error.as_ref().map(|e| e.kind),
        Some(EditorHostErrorKind::InvalidArguments)
    );

    let no_component = fx.query_snapshot(query_args(&fx.plain_node_id, [0.0, 10.0, 0.0], [0.0, -1.0, 0.0], None));
    assert_eq!(
        no_component.error.as_ref().map(|e| e.kind),
        Some(EditorHostErrorKind::State)
    );
}

#[test]
fn abort_operation_scope_restores_every_touched_terrain_tile_with_no_undo_or_redo() {
    let mut fx = QueryFixture::new("query-abort-scope");
    let tile_00 = fx
        .project_dir
        .join("assets/terrains/Terrain3D/Terrain3D-x0-y0.terrain-tile");
    let tile_10 = fx
        .project_dir
        .join("assets/terrains/Terrain3D/Terrain3D-x1-y0.terrain-tile");
    let before_00 = std::fs::read(&tile_00).expect("read tile 0,0 before");
    let before_10 = std::fs::read(&tile_10).expect("read tile 1,0 before");

    // Open a clean session on the prepared project so undo and redo stacks start empty.
    let worker = acacia_editor::project::fixture_worker_executable();
    let (mut fresh_session, _) =
        EditorSession::open_project(&fx.project_dir, Some(&worker)).expect("reopen clean session");
    let open_res = fresh_session.open_world("assets/worlds/main.acacia");
    assert_eq!(open_res.status, EditorCommandStatus::Succeeded, "{}", open_res.message);
    fx.session = fresh_session;
    assert!(!fx.session.can_undo());
    assert!(!fx.session.can_redo());

    let mut begin_args = BTreeMap::new();
    begin_args.insert("label".into(), EditorHostValue::String("Sculpt Terrain".into()));
    let begin_res = fx.dispatch(BEGIN_SCOPE_API, begin_args);
    assert!(begin_res.is_success(), "{:?}", begin_res.error);
    let scope_id = match begin_res.value {
        Some(EditorHostValue::U64(id)) => id,
        Some(EditorHostValue::I64(id)) => id as u64,
        other => panic!("expected scope id, got {other:?}"),
    };

    // Sculpt twice across the seam between tile (0, 0) and tile (1, 0) at x = 64.
    for height in [10.0, 22.0] {
        let mut brush_args = BTreeMap::new();
        brush_args.insert("node".into(), EditorHostValue::String(fx.terrain_node_id.clone()));
        brush_args.insert("operation".into(), EditorHostValue::String("setHeight".into()));
        brush_args.insert("position".into(), vec3_val([64.0, 0.0, 20.0]));
        brush_args.insert("radius".into(), EditorHostValue::F64(8.0));
        brush_args.insert("height".into(), EditorHostValue::F64(height));
        let res = fx.dispatch(APPLY_BRUSH_API, brush_args);
        assert!(res.is_success(), "{:?}", res.error);
    }

    assert_ne!(std::fs::read(&tile_00).unwrap(), before_00);
    assert_ne!(std::fs::read(&tile_10).unwrap(), before_10);

    // Abort the scope: every touched tile must revert cleanly with no undo/redo entry.
    let mut abort_args = BTreeMap::new();
    abort_args.insert("id".into(), EditorHostValue::U64(scope_id));
    let abort_res = fx.dispatch(ABORT_SCOPE_API, abort_args);
    assert!(abort_res.is_success(), "{:?}", abort_res.error);

    assert_eq!(std::fs::read(&tile_00).unwrap(), before_00, "tile 0,0 must revert");
    assert_eq!(std::fs::read(&tile_10).unwrap(), before_10, "tile 1,0 must revert");
    assert!(!fx.session.can_undo(), "abort must leave no undo entry");
    assert!(!fx.session.can_redo(), "abort must leave no redo entry");

    let after_abort = fx.query_snapshot(query_args(
        &fx.terrain_node_id,
        [64.0, 40.0, 20.0],
        [0.0, -1.0, 0.0],
        None,
    ));
    let Some(EditorHostValue::Object(hit)) = after_abort.value else {
        panic!("expected terrain hit after abort");
    };
    assert!(
        (read_f32(&hit, "height") - exact_default_flat_height()).abs() < 1e-2,
        "imported terrain height must revert to flat after abort"
    );
}
