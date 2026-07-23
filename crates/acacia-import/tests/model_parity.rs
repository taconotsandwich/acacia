//! Cross-format parity: the FBX and glTF frontends must land on identical asset
//! structures for the same logical model.
//!
//! Both fixtures (`parity.fbx`, `parity.gltf`) encode ONE model twice -- a short
//! `Bone0 -> Bone1` chain skinning a textured quad, a 1.0-second clip animating
//! `Bone1`, a named `"Bulge"` morph target, a base-color-textured material, and a
//! plain empty `Marker` parked at the asymmetric position `(1, 2, -3)`. The two
//! frontends feed the SAME shared emitter ([`acacia_model_import::emit_model`]),
//! so any divergence can only come from the frontends' coordinate/unit handling
//! or data extraction. This test imports both and asserts they agree on:
//!
//! * the node tree (names present + parent/child isomorphism);
//! * every node's local transform within `1e-4` -- the `Marker` at `(1, 2, -3)`
//!   is the **handedness arbiter**: a mirrored axis anywhere in either frontend
//!   flips a sign here and fails the test;
//! * the component set attached to each node;
//! * the skeleton (joint count, names, parent hierarchy);
//! * the animation clip count and durations;
//! * the morph-target names;
//! * the material slot count and base-color binding.
//!
//! ## Deliberate, documented normalizations
//!
//! * **Synthetic root.** Both frontends synthesize a root node named after the
//!   source file stem. The twins share the stem `parity`, so the roots compare
//!   equal by name with no special-casing. Neither format introduces an
//!   intermediate armature node here (the FBX joints are plain `LimbNode`s and
//!   the glTF joints are plain nodes), so the trees are structurally identical.
//! * **Base-color binding key.** glTF embeds the external image it resolves, so
//!   its material writes `albedo_texture` (a texture asset id). FBX leaves the
//!   unresolved external reference as a path, so its material writes
//!   `albedo_source`. Both mean "base color is textured"; the test asserts the
//!   binding is present in each and pins which key each frontend uses. This is an
//!   established, intentional frontend difference, not a parity defect.
//! * **Clip / animation names.** glTF names animations from the file; FBX names
//!   them from the take. Names are format-specific, so only clip count and
//!   duration are compared.
//!
//! ## Handedness verdict
//!
//! With the FBX fixture authored on ufbx's right-handed-Y-up target axes
//! (`UpAxis = +Y`, `FrontAxis = +Z`, `CoordAxis = +X`) and `UnitScaleFactor = 100`
//! (one unit = one metre), ufbx bakes an identity axis+unit conversion, so FBX
//! node transforms pass through unchanged -- exactly matching the natively
//! right-handed, metre-unit glTF. The `Marker` sign check confirms the two
//! frontends already agree on handedness; this test locks that invariant in place.

#![cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-animation"
))]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use acacia_animation::{AnimationClip3D, MorphTargetData, Skeleton};
use acacia_asset::{AssetKey, ImportExecuteRequest, ImportResult, ImportTarget, Importer};
use acacia_core::AssetId;
use acacia_import::{FbxImporter, GltfImporter};
use acacia_node::{NodeData, NodeFile};
use uuid::Uuid;

/// Position/scale agreement tolerance. Local transforms are copied through both
/// frontends verbatim, so they match to well within this.
const EPS: f32 = 1e-4;
/// Clip-duration tolerance: FBX durations come from `KTime` ticks resampled by
/// `bake_anim`, so they carry a hair more quantization than glTF's exact float
/// keyframe times.
const DUR_EPS: f32 = 1e-3;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-parity-{label}-{}", AssetId::new()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Everything the parity comparisons need, parsed into memory. The on-disk
/// outputs are read and discarded here so the temp cache can be removed
/// immediately.
struct Twin {
    label: &'static str,
    node_file: NodeFile,
    skeleton: Skeleton,
    /// Clip durations, one per emitted `AnimationClip3D`.
    clip_durations: Vec<f32>,
    /// Morph-target names across every emitted `MorphTargetData`.
    morph_names: Vec<String>,
    /// Number of emitted PBR material slots.
    material_count: usize,
    /// The base-color binding key present on the (single) material, if any:
    /// `"albedo_texture"` or `"albedo_source"`.
    base_color_key: Option<String>,
}

fn import(label: &'static str, importer: &dyn Importer, file: &str) -> Twin {
    let cache = temp_dir("cache");
    let source = fixtures_dir().join(file);
    let asset_id = AssetId::new();
    let source_key = AssetKey::project(format!("assets/{file}")).unwrap();
    let analyze_request = acacia_asset::ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        fixtures_dir().to_string_lossy(),
        importer.settings_schema().defaults(),
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let analysis = importer.analyze(&analyze_request).unwrap();
    analysis.validate_for(&analyze_request).unwrap();
    let ctx =
        ImportExecuteRequest::from_analysis(&analyze_request, &analysis, cache.to_string_lossy())
            .unwrap();
    let result = importer
        .execute(&ctx)
        .unwrap_or_else(|err| panic!("{label} import of {file} failed: {err:?}"));

    let twin = Twin {
        label,
        node_file: read_node_file(&result),
        skeleton: bincode::deserialize(&read_typed(&result, "Skeleton"))
            .expect("deserialize skeleton"),
        clip_durations: {
            let mut d: Vec<f32> = read_all_typed(&result, "AnimationClip3D")
                .iter()
                .map(|bytes| {
                    bincode::deserialize::<AnimationClip3D>(bytes)
                        .expect("deserialize clip")
                        .duration
                })
                .collect();
            d.sort_by(|a, b| a.total_cmp(b));
            d
        },
        morph_names: {
            let mut names: Vec<String> = read_all_typed(&result, "MorphTargetData")
                .iter()
                .flat_map(|bytes| {
                    bincode::deserialize::<MorphTargetData>(bytes)
                        .expect("deserialize morph")
                        .targets
                        .into_iter()
                        .map(|target| target.name)
                })
                .collect();
            names.sort();
            names
        },
        material_count: read_all_typed(&result, "PbrMaterial").len(),
        base_color_key: base_color_key(&result),
    };

    fs::remove_dir_all(&cache).ok();
    twin
}

fn read_node_file(result: &ImportResult) -> NodeFile {
    let output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "Node")
        .expect("a node file output");
    let bytes = fs::read(&output.output_path).expect("read packed node file");
    let file = acacia_node::binary::read_binary(&bytes).expect("decode packed node file");
    // Node-instance expansion requires a dimension on every decoded node.
    acacia_node::load::resolve_typed_node_dimensions(&file)
        .expect("emitted node file passes canonical dimension validation");
    file
}

fn read_typed(result: &ImportResult, type_name: &str) -> Vec<u8> {
    let output = result
        .outputs
        .iter()
        .find(|output| output.type_name == type_name)
        .unwrap_or_else(|| panic!("a {type_name} output"));
    fs::read(&output.output_path).expect("read output")
}

fn read_all_typed(result: &ImportResult, type_name: &str) -> Vec<Vec<u8>> {
    result
        .outputs
        .iter()
        .filter(|output| output.type_name == type_name)
        .map(|output| fs::read(&output.output_path).expect("read output"))
        .collect()
}

/// The base-color binding key on the single PBR material, if bound.
fn base_color_key(result: &ImportResult) -> Option<String> {
    let bytes = read_typed(result, "PbrMaterial");
    let table: acacia_binary::Table = toml::from_str(std::str::from_utf8(&bytes).unwrap()).unwrap();
    for key in ["albedo_texture", "albedo_source"] {
        if table.contains_key(key) {
            return Some(key.to_string());
        }
    }
    None
}

// -- node-tree helpers -------------------------------------------------------

fn node_names(file: &NodeFile) -> BTreeSet<String> {
    let names: BTreeSet<String> = file.nodes.iter().map(|node| node.name.clone()).collect();
    assert_eq!(
        names.len(),
        file.nodes.len(),
        "fixture node names must be unique for name-based matching"
    );
    names
}

fn node_by_name<'a>(file: &'a NodeFile, name: &str) -> &'a NodeData {
    file.nodes
        .iter()
        .find(|node| node.name == name)
        .unwrap_or_else(|| panic!("missing node {name}"))
}

/// Each node's parent NAME (or `None` at the synthesized root), keyed by node
/// name. Equality of these maps across the twins is tree isomorphism up to the
/// deliberately format-specific node UUIDs.
fn parent_name_map(file: &NodeFile) -> BTreeMap<String, Option<String>> {
    let by_id: HashMap<Uuid, &NodeData> = file.nodes.iter().map(|node| (node.id, node)).collect();
    file.nodes
        .iter()
        .map(|node| {
            let parent = node
                .parent
                .and_then(|pid| by_id.get(&pid))
                .map(|parent| parent.name.clone());
            (node.name.clone(), parent)
        })
        .collect()
}

fn component_keys(node: &NodeData) -> BTreeSet<String> {
    node.components.keys().cloned().collect()
}

fn quat_close(a: [f32; 4], b: [f32; 4]) -> bool {
    // Quaternions are equal up to sign, so compare via |dot| ~ 1.
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    (dot.abs() - 1.0).abs() < 1e-3
}

fn load_twins() -> (Twin, Twin) {
    let fbx_importer = FbxImporter::default();
    let gltf_importer = GltfImporter::default();
    let fbx = import("fbx", &fbx_importer, "parity.fbx");
    let gltf = import("gltf", &gltf_importer, "parity.gltf");
    (fbx, gltf)
}

// -- tests -------------------------------------------------------------------

/// Both frontends produce the same set of node names and the same parent/child
/// structure (including the shared synthesized root).
#[test]
fn node_hierarchy_is_isomorphic_by_name() {
    let (fbx, gltf) = load_twins();

    assert_eq!(
        node_names(&fbx.node_file),
        node_names(&gltf.node_file),
        "the two frontends must emit the same node names"
    );
    // Sanity: the expected cast of characters, root included.
    let expected: BTreeSet<String> = ["parity", "Rig", "Bone0", "Bone1", "Body", "Marker"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(node_names(&fbx.node_file), expected);

    assert_eq!(
        parent_name_map(&fbx.node_file),
        parent_name_map(&gltf.node_file),
        "parent/child hierarchy must be isomorphic by node name"
    );
}

/// Every node's local transform agrees within epsilon. The `Marker` at
/// `(1, 2, -3)` is the handedness arbiter: this is where a mirrored axis in
/// either frontend would surface as a sign flip.
#[test]
fn local_transforms_agree_and_marker_is_the_handedness_arbiter() {
    let (fbx, gltf) = load_twins();

    for name in node_names(&fbx.node_file) {
        let f = node_by_name(&fbx.node_file, &name);
        let g = node_by_name(&gltf.node_file, &name);
        let (ft, gt) = (
            f.transform_3d.as_ref().expect("fbx transform"),
            g.transform_3d.as_ref().expect("gltf transform"),
        );
        for axis in 0..3 {
            assert!(
                (ft.position[axis] - gt.position[axis]).abs() < EPS,
                "node {name} position mismatch on axis {axis}: fbx={:?} gltf={:?}",
                ft.position,
                gt.position
            );
            assert!(
                (ft.scale[axis] - gt.scale[axis]).abs() < EPS,
                "node {name} scale mismatch on axis {axis}: fbx={:?} gltf={:?}",
                ft.scale,
                gt.scale
            );
        }
        assert!(
            quat_close(ft.rotation, gt.rotation),
            "node {name} rotation mismatch: fbx={:?} gltf={:?}",
            ft.rotation,
            gt.rotation
        );
    }

    // The headline handedness lock: the asymmetric marker must land at exactly
    // (1, 2, -3) in BOTH frontends -- same magnitude AND same sign on every axis.
    let expected = [1.0_f32, 2.0, -3.0];
    for (label, file) in [("fbx", &fbx.node_file), ("gltf", &gltf.node_file)] {
        let marker = node_by_name(file, "Marker")
            .transform_3d
            .as_ref()
            .expect("marker transform");
        for (axis, (&position, &expected)) in
            marker.position.iter().zip(expected.iter()).enumerate()
        {
            assert!(
                (position - expected).abs() < EPS,
                "{label} marker axis {axis} = {} (expected {}); a handedness/axis flip is present",
                position,
                expected
            );
            assert_eq!(
                position.signum(),
                expected.signum(),
                "{label} marker axis {axis} has the wrong SIGN -- handedness diverged"
            );
        }
    }
}

/// The component set attached to each node is identical across frontends
/// (component descriptor ids are frontend-independent, so the skinned+morphed
/// `Body` and the plain empties must line up exactly).
#[test]
fn component_sets_match_per_node() {
    let (fbx, gltf) = load_twins();

    for name in node_names(&fbx.node_file) {
        let f = component_keys(node_by_name(&fbx.node_file, &name));
        let g = component_keys(node_by_name(&gltf.node_file, &name));
        assert_eq!(
            f, g,
            "component set for node {name} differs between frontends"
        );
    }

    // The generated root owns the shared controller state. Body keeps only the
    // render-side skin/morph consumers, while skeleton nodes carry one hidden
    // transform-animation target each.
    assert_eq!(
        component_keys(&fbx.node_file.nodes[0]).len(),
        5,
        "generated root should carry the shared animation controller stack"
    );
    assert_eq!(
        component_keys(node_by_name(&fbx.node_file, "Body")).len(),
        7,
        "Body should carry the render-side skinned+morph consumer stack"
    );
    for target in ["Rig", "Bone0", "Bone1"] {
        assert_eq!(
            component_keys(node_by_name(&fbx.node_file, target)).len(),
            1,
            "{target} should carry one transform-animation target"
        );
    }
    assert!(
        component_keys(node_by_name(&fbx.node_file, "Marker")).is_empty(),
        "Marker should be a plain empty with no components"
    );
}

/// The skeleton -- joint count, joint names, and parent hierarchy -- is
/// identical.
#[test]
fn skeleton_joint_count_names_and_hierarchy_match() {
    let (fbx, gltf) = load_twins();

    assert_eq!(fbx.skeleton.bone_count, gltf.skeleton.bone_count);
    assert_eq!(fbx.skeleton.bone_names, gltf.skeleton.bone_names);
    assert_eq!(fbx.skeleton.parent_indices, gltf.skeleton.parent_indices);

    // The concrete truth both frontends must reach.
    assert_eq!(fbx.skeleton.bone_count, 3);
    assert_eq!(fbx.skeleton.bone_names, vec!["Rig", "Bone0", "Bone1"]);
    assert_eq!(fbx.skeleton.parent_indices, vec![-1, 0, 1]);
}

/// Both frontends emit the same number of clips with matching durations.
#[test]
fn animation_clip_count_and_durations_match() {
    let (fbx, gltf) = load_twins();

    assert_eq!(
        fbx.clip_durations.len(),
        gltf.clip_durations.len(),
        "clip count differs: fbx={:?} gltf={:?}",
        fbx.clip_durations,
        gltf.clip_durations
    );
    assert_eq!(fbx.clip_durations.len(), 1, "expected exactly one clip");

    for (f, g) in fbx.clip_durations.iter().zip(&gltf.clip_durations) {
        assert!(
            (f - g).abs() < DUR_EPS,
            "clip duration mismatch: fbx={f} gltf={g}"
        );
        assert!(
            (f - 1.0).abs() < DUR_EPS,
            "clip should be the authored 1.0s, got fbx={f}"
        );
    }
}

/// Morph-target names round-trip identically.
#[test]
fn morph_target_names_match() {
    let (fbx, gltf) = load_twins();

    assert_eq!(
        fbx.morph_names, gltf.morph_names,
        "morph-target names differ between frontends"
    );
    assert_eq!(fbx.morph_names, vec!["Bulge".to_string()]);
}

/// Both frontends emit a single material slot with a bound base-color texture.
/// The binding KEY differs by design (documented at the module level): glTF
/// embeds its resolved external image (`albedo_texture`), FBX keeps the
/// unresolved reference as a path (`albedo_source`). Both mean "base color is
/// textured".
#[test]
fn material_slot_count_and_base_color_binding_match() {
    let (fbx, gltf) = load_twins();

    assert_eq!(fbx.material_count, 1, "fbx material slot count");
    assert_eq!(gltf.material_count, 1, "gltf material slot count");

    assert!(
        fbx.base_color_key.is_some(),
        "fbx material must bind a base-color texture"
    );
    assert!(
        gltf.base_color_key.is_some(),
        "gltf material must bind a base-color texture"
    );

    // Pin the intentional, documented key difference so a future change that
    // silently converges (or diverges further) is caught and re-examined.
    assert_eq!(fbx.base_color_key.as_deref(), Some("albedo_source"));
    assert_eq!(gltf.base_color_key.as_deref(), Some("albedo_texture"));

    // Silence unused-field warnings on the label without asserting on it.
    assert_eq!(fbx.label, "fbx");
    assert_eq!(gltf.label, "gltf");
}
