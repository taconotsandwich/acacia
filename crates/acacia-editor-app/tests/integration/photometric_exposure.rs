use super::*;

use acacia_asset::{ImportRecord, ImportTarget, ManifestOutput, ProjectImportStore, hash_bytes};
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_mesh::{cube_mesh, encode_mesh};
use acacia_node::{NodeData, NodeHeader, NodeSettings, TransformData3D};
use std::path::Path;
use uuid::Uuid;

const FRAME_WIDTH: u32 = 160;
const FRAME_HEIGHT: u32 = 160;
const WINDOW_SIZE: u32 = 16;
const SETTLE_FRAMES: u8 = 3;

const MESH_ASSET_ID: &str = "10000000-0000-4000-8000-000000000001";
const PBR_MATERIAL_ASSET_ID: &str = "10000000-0000-4000-8000-000000000002";
const UNLIT_MATERIAL_ASSET_ID: &str = "10000000-0000-4000-8000-000000000003";

const LIT_WINDOW: (u32, u32) = (40, 80);
const UNLIT_WINDOW: (u32, u32) = (120, 80);

#[derive(Clone, Copy)]
struct FrameSpec {
    label: &'static str,
    ev100: f32,
    sun: bool,
    bulb: bool,
}

const FRAME_A: FrameSpec = FrameSpec {
    label: "A",
    ev100: 15.0,
    sun: true,
    bulb: true,
};
const FRAME_B: FrameSpec = FrameSpec {
    label: "B",
    ev100: 15.0,
    sun: true,
    bulb: false,
};
const FRAME_C: FrameSpec = FrameSpec {
    label: "C",
    ev100: 3.0,
    sun: false,
    bulb: true,
};
const FRAME_D: FrameSpec = FrameSpec {
    label: "D",
    ev100: 3.0,
    sun: false,
    bulb: false,
};

fn compiled_material(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn write_manifest_output(
    project_root: &Path,
    source_path: &str,
    asset_id: AssetId,
    type_name: &str,
    bytes: &[u8],
) {
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let mut registry: toml::Value =
        toml::from_str(&write.registry_mut().to_toml().unwrap()).unwrap();
    let entry = toml::from_str(&format!(
        "id = \"{asset_id}\"\npath = \"{source_path}\"\nkey = \"project://{source_path}\"\ntype_name = \"{type_name}\"\n[importer]\nimporter_id = \"test.model\"\n[importer.settings]\n"
    ))
    .unwrap();
    registry["assets"].as_array_mut().unwrap().push(entry);
    *write.registry_mut() =
        acacia_asset::AssetRegistry::from_toml(&toml::to_string(&registry).unwrap()).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{asset_id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    asset_id,
                    acacia_asset::AssetKey::project(source_path).unwrap(),
                    hash_bytes(bytes),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.model",
                    "1",
                    "test",
                    "test-package",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: None,
                type_name: type_name.to_string(),
                object_sha256,
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

fn publish_scene_assets(project_root: &Path) {
    let mesh_id = MESH_ASSET_ID.parse().unwrap();
    let pbr_material_id = PBR_MATERIAL_ASSET_ID.parse().unwrap();
    let unlit_material_id = UNLIT_MATERIAL_ASSET_ID.parse().unwrap();

    write_manifest_output(
        project_root,
        "assets/photometric-exposure-cube.mesh",
        mesh_id,
        "acacia.mesh.mesh",
        &encode_mesh(&cube_mesh()).unwrap(),
    );
    write_manifest_output(
        project_root,
        "assets/photometric-exposure-lit.material",
        pbr_material_id,
        "Material",
        &compiled_material(
            r#"type = "acacia.material.pbrmaterial"
base_color = [0.18, 0.18, 0.18, 1.0]
metallic = 0.0
roughness = 0.8
emissive_color = [0.0, 0.0, 0.0]
emissive_strength = 0.0
alpha_mode = "opaque"
"#,
        ),
    );
    write_manifest_output(
        project_root,
        "assets/photometric-exposure-unlit.material",
        unlit_material_id,
        "Material",
        &compiled_material(
            r#"type = "acacia.material.unlitmaterial"
base_color = [0.2, 0.6, 0.9, 1.0]
alpha_mode = "opaque"
"#,
        ),
    );
}

fn fields<const N: usize>(entries: [(&str, Value); N]) -> Table {
    let mut table = Table::new();
    for (key, value) in entries {
        table.insert(key.to_string(), value);
    }
    table
}

fn components<const N: usize>(entries: [(&str, Table); N]) -> Table {
    let mut table = Table::new();
    for (key, value) in entries {
        table.insert(key.to_string(), Value::Table(value));
    }
    table
}

fn float_array<const N: usize>(values: [f32; N]) -> Value {
    Value::Array(
        values
            .into_iter()
            .map(|value| Value::Float(value as f64))
            .collect(),
    )
}

fn mesh_components(material_id: &str) -> Table {
    components([
        (
            "MeshFilter3D",
            fields([("Mesh", Value::String(MESH_ASSET_ID.to_string()))]),
        ),
        (
            "MeshRenderer3D",
            fields([("Material", Value::String(material_id.to_string()))]),
        ),
    ])
}

fn node_3d(
    id: u128,
    name: &str,
    order: i32,
    parent: Option<Uuid>,
    transform: TransformData3D,
    components: Table,
) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.into(),
        order,
        parent,
        dimension: Some("3d".into()),
        transform_3d: Some(transform),
        transform_2d: None,
        components,
        scripts: Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn exposure_scene(ev100: f32, sun: bool, bulb: bool) -> NodeFile {
    const ROOT_ID: u128 = 0x2000;
    let root_id = Uuid::from_u128(ROOT_ID);
    let camera = components([(
        "Camera3D",
        fields([
            ("Priority", Value::Integer(0)),
            ("ClearMode", Value::String("SolidColor".to_string())),
            ("ClearColorR", Value::Float(0.0)),
            ("ClearColorG", Value::Float(0.0)),
            ("ClearColorB", Value::Float(0.0)),
            ("ClearColorA", Value::Float(1.0)),
            ("ExposureEv100", Value::Float(ev100 as f64)),
            ("ExposureCompensation", Value::Float(0.0)),
        ]),
    )]);
    let directional_light = components([(
        "DirectionalLight3D",
        fields([
            ("color", float_array([1.0, 1.0, 1.0])),
            ("intensity", Value::Float(100_000.0)),
            ("casts_shadows", Value::Boolean(true)),
            ("contact_shadows", Value::Boolean(false)),
            ("angular_diameter", Value::Float(0.53)),
            ("shadow_resolution", Value::Integer(1024)),
            (
                "__acacia",
                Value::Table(fields([("enabled", Value::Boolean(sun))])),
            ),
        ]),
    )]);
    let point_light = components([(
        "PointLight3D",
        fields([
            ("color", float_array([1.0, 1.0, 1.0])),
            ("intensity", Value::Float(800.0)),
            ("range", Value::Float(8.0)),
            ("casts_shadows", Value::Boolean(true)),
            ("contact_shadows", Value::Boolean(false)),
            ("source_radius", Value::Float(0.0)),
            ("shadow_resolution", Value::Integer(1024)),
            (
                "__acacia",
                Value::Table(fields([("enabled", Value::Boolean(bulb))])),
            ),
        ]),
    )]);

    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x2001),
            name: "PhotometricExposure".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(
                ROOT_ID,
                "Root",
                0,
                None,
                TransformData3D::default(),
                Table::new(),
            ),
            node_3d(
                0x2002,
                "Camera",
                0,
                Some(root_id),
                TransformData3D {
                    position: [0.0, 0.0, 4.0],
                    rotation: [0.0, 1.0, 0.0, 0.0],
                    ..TransformData3D::default()
                },
                camera,
            ),
            node_3d(
                0x2003,
                "LitCube",
                1,
                Some(root_id),
                TransformData3D {
                    position: [-1.2, 0.0, 0.0],
                    ..TransformData3D::default()
                },
                mesh_components(PBR_MATERIAL_ASSET_ID),
            ),
            node_3d(
                0x2004,
                "UnlitCube",
                2,
                Some(root_id),
                TransformData3D {
                    position: [1.2, 0.0, 0.0],
                    ..TransformData3D::default()
                },
                mesh_components(UNLIT_MATERIAL_ASSET_ID),
            ),
            node_3d(
                0x2005,
                "Sun",
                3,
                Some(root_id),
                TransformData3D {
                    rotation: [0.0, 1.0, 0.0, 0.0],
                    ..TransformData3D::default()
                },
                directional_light,
            ),
            node_3d(
                0x2006,
                "Bulb",
                4,
                Some(root_id),
                TransformData3D {
                    position: [-1.2, 0.0, 2.0],
                    ..TransformData3D::default()
                },
                point_light,
            ),
        ],
    }
}

fn capture_frames(specs: &[FrameSpec]) -> Option<Vec<Vec<u8>>> {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(FRAME_WIDTH, FRAME_HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping photometric exposure render test: no GPU adapter available");
        return None;
    }

    let project = tempfile::tempdir().unwrap();
    publish_scene_assets(project.path());
    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), ImportTarget::default())
        .unwrap();

    let mut frames = Vec::with_capacity(specs.len());
    for spec in specs {
        let world = exposure_scene(spec.ev100, spec.sun, spec.bulb);
        renderer
            .reload_runtime_world(&world)
            .unwrap_or_else(|error| panic!("load frame {} scene: {error}", spec.label));

        let mut frame = Vec::new();
        for _ in 0..SETTLE_FRAMES {
            renderer.render_runtime();
            frame = renderer
                .wait_for_pending_readback(std::time::Duration::from_secs(5))
                .unwrap_or_else(|| panic!("frame {} readback timed out", spec.label));
        }
        assert_eq!(
            frame.len(),
            (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize,
            "frame {} readback dimensions",
            spec.label
        );
        frames.push(frame);
    }
    Some(frames)
}

fn window_bytes(frame: &[u8], cx: u32, cy: u32) -> Vec<u8> {
    assert_eq!(frame.len(), (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize);
    let half = WINDOW_SIZE / 2;
    assert!(cx >= half && cx + half <= FRAME_WIDTH);
    assert!(cy >= half && cy + half <= FRAME_HEIGHT);

    let mut bytes = Vec::with_capacity((WINDOW_SIZE * WINDOW_SIZE * 4) as usize);
    for y in cy - half..cy + half {
        for x in cx - half..cx + half {
            let offset = ((y * FRAME_WIDTH + x) * 4) as usize;
            bytes.extend_from_slice(&frame[offset..offset + 4]);
        }
    }
    bytes
}

fn window_mean(frame: &[u8], cx: u32, cy: u32) -> [f64; 3] {
    let bytes = window_bytes(frame, cx, cy);
    let mut sum = [0.0; 3];
    for pixel in bytes.as_chunks::<4>().0 {
        for channel in 0..3 {
            sum[channel] += f64::from(pixel[channel]);
        }
    }
    let pixel_count = f64::from(WINDOW_SIZE * WINDOW_SIZE);
    sum.map(|channel| channel / pixel_count)
}

fn log_window_means(label: &str, frame: &[u8]) -> ([f64; 3], [f64; 3]) {
    let lit = window_mean(frame, LIT_WINDOW.0, LIT_WINDOW.1);
    let unlit = window_mean(frame, UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    eprintln!("frame {label}: lit mean {lit:?}, unlit mean {unlit:?}");
    (lit, unlit)
}

fn assert_frame_a_framing(frame: &[u8]) {
    let lit = window_mean(frame, LIT_WINDOW.0, LIT_WINDOW.1);
    let unlit = window_mean(frame, UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    assert!(
        lit.iter().all(|channel| *channel > 0.0),
        "frame A lit window is black; check scene framing: {lit:?}"
    );
    assert!(
        unlit.iter().all(|channel| *channel > 0.0),
        "frame A unlit window is black; check scene framing: {unlit:?}"
    );

    let unlit_bytes = window_bytes(frame, UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    let first = &unlit_bytes[..4];
    for (index, pixel) in unlit_bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            pixel, first,
            "frame A unlit window crosses an edge at sample {index}"
        );
    }
}

#[test]
fn daylight_hides_an_800_lumen_bulb() {
    let Some(frames) = capture_frames(&[FRAME_A, FRAME_B]) else {
        return;
    };
    let (a_lit, _) = log_window_means("A", &frames[0]);
    let (b_lit, _) = log_window_means("B", &frames[1]);
    assert_frame_a_framing(&frames[0]);

    for channel in 0..3 {
        let difference = (a_lit[channel] - b_lit[channel]).abs();
        assert!(
            difference <= 1.0,
            "daylight bulb delta in channel {channel} was {difference}, A={a_lit:?}, B={b_lit:?}"
        );
    }
}

#[test]
fn an_interior_exposure_makes_the_same_bulb_dominant() {
    let Some(frames) = capture_frames(&[FRAME_C, FRAME_D]) else {
        return;
    };
    let (c_lit, _) = log_window_means("C", &frames[0]);
    let (d_lit, _) = log_window_means("D", &frames[1]);

    for channel in 0..3 {
        let rise = c_lit[channel] - d_lit[channel];
        assert!(
            rise >= 25.0,
            "interior bulb rise in channel {channel} was {rise}, C={c_lit:?}, D={d_lit:?}"
        );
    }
}

#[test]
fn unlit_colour_is_identical_across_twelve_stops_of_exposure() {
    let Some(frames) = capture_frames(&[FRAME_A, FRAME_B, FRAME_C, FRAME_D]) else {
        return;
    };
    for (label, frame) in ["A", "B", "C", "D"].into_iter().zip(&frames) {
        log_window_means(label, frame);
    }
    assert_frame_a_framing(&frames[0]);

    let a = window_bytes(&frames[0], UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    let b = window_bytes(&frames[1], UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    let c = window_bytes(&frames[2], UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    let d = window_bytes(&frames[3], UNLIT_WINDOW.0, UNLIT_WINDOW.1);
    assert_eq!(&a, &b, "unlit window changed from frame A to B");
    assert_eq!(&a, &c, "unlit window changed from frame A to C");
    assert_eq!(&a, &d, "unlit window changed from frame A to D");
}

#[test]
fn daylight_exposes_the_lit_surface_rather_than_crushing_it() {
    let Some(frames) = capture_frames(&[FRAME_A]) else {
        return;
    };
    let (lit, _) = log_window_means("A", &frames[0]);
    assert_frame_a_framing(&frames[0]);

    for (channel, mean) in lit.into_iter().enumerate() {
        assert!(
            (25.0..=250.0).contains(&mean),
            "daylight lit mean in channel {channel} was {mean}, full mean={lit:?}"
        );
    }
}
