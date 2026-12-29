use super::*;
use acacia_asset::Importer;
use acacia_core::AssetId;
#[cfg(feature = "mesh")]
use acacia_core::AssetState;
#[cfg(feature = "mesh")]
use acacia_loader::{AssetLoader, AssetServer, LoadContext};
use std::fs;
use std::path::Path;

fn make_temp_dir(name: &str) -> std::path::PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-fbx-import-{name}-{id}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

// A single-triangle ASCII FBX 7.4 source. ufbx surfaces this as one mesh
// node (Geometry 100 attached to the "Triangle" Model 200), which the shared
// model IR emits to the canonical mesh cache. The three control points carry
// distinct positions, so the emitter's per-corner dedup keeps three vertices
// with indices 0,1,2. `AdjustTransforms` leaves geometry in object space, so
// the vertex positions round-trip unchanged. Replaces the older hand-rolled
// binary fixture, which ufbx parsed to an empty document.
#[cfg(feature = "mesh")]
const TRIANGLE_FBX: &str = r#"; FBX 7.4.0 project file
; Hand-authored ASCII fixture: a single-triangle mesh.
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",1
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",2
		P: "FrontAxisSign", "int", "Integer", "",1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}

Objects:  {
	Geometry: 100, "Geometry::Triangle", "Mesh" {
		Vertices: *9 {
			a: 0,0,0, 1,0,0, 0,1,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
	}
	Model: 200, "Model::Triangle", "Mesh" {
		Version: 232
	}
}

Connections:  {
	C: "OO",100,200
	C: "OO",200,0
}
"#;

#[cfg(feature = "mesh")]
#[test]
fn direct_import_emits_loadable_canonical_mesh() {
    let asset_dir = make_temp_dir("direct-assets");
    let cache_dir = make_temp_dir("direct-cache");
    let source = asset_dir.join("triangle.fbx");
    fs::write(&source, TRIANGLE_FBX).expect("write fbx");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        importer(true).settings_schema().defaults(),
    );
    let result = importer(true).execute(&ctx, &mut ()).expect("import fbx");
    let output = &result.outputs[0];
    assert!(Path::new(&output.output_path).exists());
    assert!(output.output_path.ends_with(".acaciadata"));
    assert!(output.dependencies.is_empty());

    let bytes = fs::read(&output.output_path).expect("read cached mesh");
    let mut load_ctx = LoadContext::new(asset_id);
    let mesh = acacia_mesh::MeshLoader
        .load(&bytes, &mut load_ctx)
        .expect("cached FBX mesh should load");
    assert_eq!(mesh.vertex_count(), 3);
    assert_eq!(mesh.index_count(), 3);
    assert_eq!(acacia_mesh::engine::positions(&mesh)[0], [0.0, 0.0, 0.0]);
    assert_eq!(acacia_mesh::engine::positions(&mesh)[1], [1.0, 0.0, 0.0]);
    assert_eq!(acacia_mesh::engine::positions(&mesh)[2], [0.0, 1.0, 0.0]);

    let mut server = AssetServer::new();
    server.register_loader(acacia_mesh::MeshLoader);
    let handle = server.load_from_bytes::<acacia_mesh::Mesh>(asset_id, &bytes);
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().expect("runtime mesh should be loaded").vertex_count(), 3);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn disabled_animation_package_suppresses_animation_outputs() {
    let cache_dir = make_temp_dir("static-cache");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-fbx/tests/fixtures/skinned.fbx");
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        importer(false).settings_schema().defaults(),
    );

    let result = importer(false)
        .execute(&ctx, &mut ())
        .expect("import static FBX through animation-capable binary");

    assert_eq!(
        importer(false).metadata().algorithm_version,
        crate::FBX_IMPORTER_STATIC_ALGORITHM
    );
    #[cfg(feature = "animation")]
    assert_eq!(
        importer(true).metadata().algorithm_version,
        crate::FBX_IMPORTER_ANIMATED_ALGORITHM
    );

    assert!(result.outputs.iter().all(|output| !matches!(
        output.type_name.as_str(),
        "acacia.animation3d.skeleton"
            | "acacia.animation3d.skin"
            | "acacia.animation3d.animationclip3d"
            | "acacia.animation3d.animationgraph"
            | "acacia.animation3d.morphtargetdata"
    )));

    fs::remove_dir_all(&cache_dir).ok();
}
