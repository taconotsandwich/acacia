//! Offscreen rendering of geometry that only the project's import store can
//! serve.
//!
//! An editor-time project has no built runtime catalog, so the asset server
//! resolves none of its imported assets and no number of extra frames would:
//! nothing ever issues the load. `render_frame` therefore hydrates imported
//! handles straight out of the import store, the same way the interactive
//! viewport does. Without that, every one of these worlds renders as the bare
//! clear colour with a placeholder cube standing in for the real mesh.

use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use std::path::Path;

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

use super::{RENDER_3D, one_render_at_a_time, project_manifest, skip_if_no_gpu};

// A camera alone, the control render the imported worlds are measured against.
fn camera_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "RenderTest"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000c1"
name = "Camera"
order = 0
dimension = "3d"

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.05
ClearColorG = 0.55
ClearColorB = 0.65
ClearColorA = 1.0
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

// A camera plus a node instanced from an imported FBX. The instance expands to
// a node carrying `MeshFilter` pointing at the imported mesh's asset id.
fn imported_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000af"
name = "ImportedTest"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Camera"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 3.0]
rotation = [0.0, 1.0, 0.0, 0.0]

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.05
ClearColorG = 0.55
ClearColorB = 0.65
ClearColorA = 1.0

[[node]]
id = "00000000-0000-0000-0000-0000000000b2"
name = "ImportedModel"
order = 1
dimension = "3d"
instance = "assets/wall.fbx#node.acacia"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

// The same scene under a different node file id, so the two tests cannot share
// a cached expansion.
fn skinned_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000b9"
name = "SkinnedImportedTest"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000ba"
name = "Camera"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 3.0]
rotation = [0.0, 1.0, 0.0, 0.0]

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.05
ClearColorG = 0.55
ClearColorB = 0.65
ClearColorA = 1.0

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "ImportedModel"
order = 1
dimension = "3d"
instance = "assets/wall.fbx#node.acacia"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

// Enable the packages the skinned path needs. `render_frame` draws with the
// project's engine packages, and without `acacia-animation3d` the imported
// skin components would not even register.
const SKINNED_PACKAGES: &[&str] = &["acacia-rendering", "acacia-rendering3d", "acacia-animation3d"];

// An ASCII FBX 7.4 quad spanning 16 units on each side, facing +Z, with
// `UnitScaleFactor` 100 so one unit is one metre and the import's unit
// conversion leaves the node transform at identity. At the test camera's
// distance the quad more than fills the frame, while the placeholder cube
// `render_frame` stands in for unresolved geometry covers only the middle. That
// difference is what the assertions below read.
const WALL_FBX: &str = r#"; FBX 7.4.0 project file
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
		P: "UnitScaleFactor", "double", "Number", "",100
	}
}

Objects:  {
	Geometry: 100, "Geometry::Wall", "Mesh" {
		Vertices: *12 {
			a: -8,-8,0, 8,-8,0, 8,8,0, -8,8,0
		}
		PolygonVertexIndex: *4 {
			a: 0,1,2,-4
		}
		LayerElementNormal: 0 {
			Version: 101
			Name: ""
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			Normals: *12 {
				a: 0,0,1, 0,0,1, 0,0,1, 0,0,1
			}
		}
		LayerElementUV: 0 {
			Version: 101
			Name: "UVMap"
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			UV: *8 {
				a: 0,0, 1,0, 1,1, 0,1
			}
		}
		Layer: 0 {
			Version: 100
			LayerElement:  {
				Type: "LayerElementNormal"
				TypedIndex: 0
			}
			LayerElement:  {
				Type: "LayerElementUV"
				TypedIndex: 0
			}
		}
	}
	Model: 200, "Model::Wall", "Mesh" {
		Version: 232
	}
}

Connections:  {
	C: "OO",100,200
	C: "OO",200,0
}
"#;

// The same wall, bound rigidly to a single bone whose bind pose is the
// identity, so a correctly skinned frame is pixel-for-pixel the unskinned one.
// This is the shape real character content takes, and it exercises a route the
// unskinned wall cannot reach: draw-list collection sends anything carrying
// `SkinnedMeshRenderer` down the skinned path only, and that path drops the
// entity outright unless the skin, the skeleton and the mesh all hydrated and
// agree vertex for vertex.
const SKINNED_WALL_FBX: &str = r#"; FBX 7.4.0 project file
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
		P: "UnitScaleFactor", "double", "Number", "",100
	}
}

Objects:  {
	Geometry: 100, "Geometry::Wall", "Mesh" {
		Vertices: *12 {
			a: -8,-8,0, 8,-8,0, 8,8,0, -8,8,0
		}
		PolygonVertexIndex: *4 {
			a: 0,1,2,-4
		}
		LayerElementNormal: 0 {
			Version: 101
			Name: ""
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			Normals: *12 {
				a: 0,0,1, 0,0,1, 0,0,1, 0,0,1
			}
		}
		LayerElementUV: 0 {
			Version: 101
			Name: "UVMap"
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			UV: *8 {
				a: 0,0, 1,0, 1,1, 0,1
			}
		}
		Layer: 0 {
			Version: 100
			LayerElement:  {
				Type: "LayerElementNormal"
				TypedIndex: 0
			}
			LayerElement:  {
				Type: "LayerElementUV"
				TypedIndex: 0
			}
		}
	}
	Model: 300, "Model::WallMesh", "Mesh" {
		Version: 232
	}
	Model: 200, "Model::Root", "LimbNode" {
		Version: 232
		Properties70:  {
			P: "Lcl Translation", "Lcl Translation", "", "A",0,0,0
		}
	}
	Deformer: 500, "Deformer::WallSkin", "Skin" {
		Version: 101
		Link_DeformAcuracy: 50
	}
	Deformer: 510, "SubDeformer::WallRootCluster", "Cluster" {
		Version: 100
		Indexes: *4 {
			a: 0,1,2,3
		}
		Weights: *4 {
			a: 1,1,1,1
		}
		Transform: *16 {
			a: 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1
		}
		TransformLink: *16 {
			a: 1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1
		}
	}
}

Connections:  {
	C: "OO",100,300
	C: "OO",500,100
	C: "OO",510,500
	C: "OO",200,510
	C: "OO",200,0
	C: "OO",300,0
}
"#;

/// Run the real FBX importer over `fbx` and publish its outputs into the
/// project's import store, the way the editor's import pipeline would.
fn import_wall_fbx(project: &Path, fbx: &str) {
    use acacia_asset::Importer;

    let assets = project.join("assets");
    std::fs::create_dir_all(&assets).expect("create assets dir");
    let source = assets.join("wall.fbx");
    std::fs::write(&source, fbx).expect("write FBX source");

    let source_id = acacia_core::AssetId::new();
    let subasset_id = acacia_core::AssetId::subasset(source_id, "node.acacia");
    let target = acacia_asset::ImportTarget::default();
    let importer = acacia_fbx::FbxImporter;
    let identity = acacia_asset::ImportActionIdentity::new(
        acacia_asset::ImportPrimaryInput::new(
            source_id,
            acacia_asset::AssetKey::project("assets/wall.fbx").unwrap(),
            acacia_asset::hash_file(&source).unwrap(),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        importer.settings_schema().defaults(),
        target.clone(),
        acacia_asset::ImporterActionIdentity::new(
            "fbx",
            acacia_fbx::FBX_IMPORTER_ANIMATED_ALGORITHM,
            "1",
            "acacia-import-fbx",
            "acacia-test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();

    let mut write = acacia_asset::ProjectImportStore::begin_write(project).expect("begin project import write");
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{source_id}"
path = "assets/wall.fbx"
key = "project://assets/wall.fbx"
type_name = "acacia.mesh.mesh"

[assets.importer]
importer_id = "fbx"

[assets.importer.settings]

[[assets]]
id = "{subasset_id}"
path = "assets/wall.fbx#node.acacia"
key = "project://assets/wall.fbx#node.acacia"
type_name = "acacia.node.nodeasset"
"#
    ))
    .expect("parse registry");

    let savepoint = write.begin_savepoint().expect("begin savepoint");
    // Import straight into the savepoint's staging directory so the emitted
    // artifacts are the exact bytes published.
    let request = acacia_asset::ImportExecuteRequest::new(
        identity,
        source.to_string_lossy().to_string(),
        savepoint.output_dir().to_string_lossy().to_string(),
        project.to_string_lossy().to_string(),
    )
    .expect("build import request");
    let result = importer.execute(&request, &mut ()).expect("import wall.fbx");
    assert!(
        result
            .outputs
            .iter()
            .any(|output| output.subasset.as_deref() == Some("node.acacia")),
        "the FBX importer must emit a node asset for the scene to instance"
    );

    let staged: Vec<std::path::PathBuf> = result
        .outputs
        .iter()
        .map(|output| std::path::PathBuf::from(&output.output_path))
        .collect();
    let prepared = savepoint.prepare(&staged).expect("prepare FBX outputs");
    let outputs: Vec<acacia_asset::ManifestOutput> = prepared
        .outputs()
        .zip(result.outputs.iter())
        .map(|(prepared, output)| acacia_asset::ManifestOutput {
            asset_id: output.asset_id,
            subasset: output.subasset.clone(),
            type_name: output.type_name.clone(),
            object_sha256: prepared.object_sha256().clone(),
            dependencies: output.dependencies.clone(),
        })
        .collect();
    // Register every subasset the importer emitted, as the import pipeline
    // does, so Play can mount the imports.
    for output in &result.outputs {
        if let Some(fragment) = &output.subasset {
            write
                .registry_mut()
                .register_generated_subasset(source_id, fragment, output.type_name.clone())
                .expect("register an FBX subasset");
        }
    }
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: request.identity().clone(),
            outputs,
        })
        .expect("record FBX import");
    write.publish_savepoint(prepared).expect("publish FBX outputs");
    write.commit().expect("commit project import generation");
}

/// Import `fbx`, render `scene` against it, and report the fraction of pixels
/// that differ from an empty frame's clear colour.
///
/// `None` means the machine has no GPU adapter and the caller should skip. The
/// clear colour is sampled from a control render rather than assumed, which
/// keeps the measurement independent of the render stack's colour handling.
fn imported_wall_coverage(scene: &str, fbx: &str, packages: &[&str], tag: &str) -> Option<f32> {
    crate::initialize_editor_registry();
    let world: NodeFile = toml::from_str(scene).expect("parse imported world");
    let project_dir = tempfile::tempdir().expect("create temp project");
    // The importer rejects a non-canonical asset root, and macOS hands out
    // `/var/...` temp paths that are symlinks into `/private/var/...`.
    let project = std::fs::canonicalize(project_dir.path()).expect("canonicalize project root");
    std::fs::write(
        project.join("test-project.acaprj"),
        project_manifest("imported-fbx-render-test", packages),
    )
    .expect("write project manifest");
    import_wall_fbx(&project, fbx);

    let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post", "acacia-animation3d"]);

    let empty: NodeFile = toml::from_str(&camera_scene()).expect("parse camera world");
    let empty_out = std::env::temp_dir().join(format!("acacia-render-test-{tag}-empty.png"));
    let _ = std::fs::remove_file(&empty_out);
    let control = {
        let _serial = one_render_at_a_time();
        backend.render_frame(&empty, &project, 320, 180, &empty_out)
    };
    match control {
        Ok(_) => {}
        Err(err) if skip_if_no_gpu(&err) => return None,
        Err(err) => panic!("control render failed: {err}"),
    }
    let clear = *image::open(&empty_out)
        .expect("open control image")
        .to_rgba8()
        .get_pixel(0, 0);

    let out = std::env::temp_dir().join(format!("acacia-render-test-{tag}.png"));
    let _ = std::fs::remove_file(&out);
    let rendered = {
        let _serial = one_render_at_a_time();
        backend.render_frame(&world, &project, 320, 180, &out)
    };
    let frame = match rendered {
        Ok(frame) => frame,
        Err(err) if skip_if_no_gpu(&err) => return None,
        Err(err) => panic!("render failed: {err}"),
    };
    assert_eq!((frame.width, frame.height), (320, 180));

    let image = image::open(&out).expect("open rendered imported image").to_rgba8();
    let total = (image.width() * image.height()) as f32;
    let covered = image.pixels().filter(|px| **px != clear).count() as f32;
    Some(covered / total)
}

// The imported wall spans 16 metres and sits 3 metres from the camera, so it
// covers the frame edge to edge. The placeholder cube `render_frame` stands in
// when geometry stays unresolved is one metre across and covers under a quarter
// of it, which is what this threshold separates.
const FULL_COVERAGE: f32 = 0.99;

#[test]
fn render_imported_fbx_geometry_to_image() {
    let Some(coverage) = imported_wall_coverage(&imported_scene(), WALL_FBX, RENDER_3D, "imported") else {
        return;
    };
    assert!(
        coverage > FULL_COVERAGE,
        "the imported wall should cover the whole frame, but only {:.1}% of pixels differ from the \
         clear colour: the imported mesh never hydrated, so a placeholder cube stood in for it",
        100.0 * coverage
    );
}

#[test]
fn render_imported_skinned_fbx_geometry_to_image() {
    let Some(coverage) =
        imported_wall_coverage(&skinned_scene(), SKINNED_WALL_FBX, SKINNED_PACKAGES, "imported-skinned")
    else {
        return;
    };
    assert!(
        coverage > FULL_COVERAGE,
        "the imported skinned wall binds rigidly to one bone at the identity bind pose, so it \
         should cover the whole frame exactly as the unskinned wall does, but only {:.1}% of \
         pixels differ from the clear colour: the mesh, skin or skeleton never hydrated, and \
         draw-list collection drops a skinned entity whose skin does not match its mesh",
        100.0 * coverage
    );
}

const UV_LAYER_ELEMENT: &str = r#"		LayerElementUV: 0 {
			Version: 101
			Name: "UVMap"
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			UV: *8 {
				a: 0,0, 1,0, 1,1, 0,1
			}
		}
"#;

const UV_LAYER_ENTRY: &str = r#"			LayerElement:  {
				Type: "LayerElementUV"
				TypedIndex: 0
			}
"#;

/// The skinned wall with its UV layer removed. The importer bakes that as
/// `MeshVertexAttributes::PositionNormal`, which carries no UVs and no tangents.
fn skinned_wall_fbx_without_uvs() -> String {
    let mut fbx = SKINNED_WALL_FBX.to_string();
    for block in [UV_LAYER_ELEMENT, UV_LAYER_ENTRY] {
        assert!(
            fbx.contains(block),
            "the skinned wall fixture no longer contains the UV block this strips"
        );
        fbx = fbx.replace(block, "");
    }
    fbx
}

#[test]
fn render_imported_skinned_fbx_without_uvs_to_image() {
    let Some(coverage) = imported_wall_coverage(
        &skinned_scene(),
        &skinned_wall_fbx_without_uvs(),
        SKINNED_PACKAGES,
        "imported-skinned-no-uvs",
    ) else {
        return;
    };
    assert!(
        coverage > FULL_COVERAGE,
        "a skinned mesh without UVs bakes as PositionNormal, and its skinned vertex buffer \
         still feeds a pipeline laid out for canonical surface vertices, so it should cover \
         the frame exactly as the textured skinned wall does, but only {:.1}% of pixels \
         differ from the clear colour",
        100.0 * coverage
    );
}
