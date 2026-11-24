//! The shaders a material shader declares as its surface: an import for the
//! editor compiles every variant the engine's surface passes select.

use std::collections::BTreeSet;
use std::path::Path;

use acacia_asset::{CompiledOutputState, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_graph::GraphId;
use acacia_material::surface_variants::SurfaceShaderKind;
use acacia_shader::{ShaderGraphDescriptorKeys as Keys, ShaderLibrary, VariantKey};

use super::color_output_graph;
use super::shader_subgraphs::{scale_subgraph, using_subgraph};
use crate::support;

const UNLIT_DESCRIPTOR: &str = r#"type = "acacia.material.materialshader"
schema = 0
shader = "project://assets/surface.wgsl"

[[properties]]
kind = "color"
name = "tint"
default = { color = { r = 0.2, g = 0.4, b = 0.6, a = 1.0 } }

[unlit]
"#;

/// An unlit surface provider that returns its tint scaled by `scale`.
fn unlit_provider(scale: &str) -> String {
    format!(
        "struct Params {{ tint: vec4<f32>, _acacia_alpha_cutoff: f32, _acacia_double_sided: u32 }};\n\
         @group(3) @binding(0) var<uniform> material: Params;\n\
         fn sample_unlit_surface(input: VertexOutput) -> vec4<f32> {{ return material.tint * {scale}; }}\n\
         fn material_alpha_cutoff(input: VertexOutput) -> f32 {{ return material._acacia_alpha_cutoff; }}\n"
    )
}

/// The variants of `kind`'s contract for the project shader `shader`.
fn contract_variants(shader: AssetId, kind: SurfaceShaderKind) -> BTreeSet<VariantKey> {
    kind.define_sets()
        .iter()
        .map(|defines| {
            VariantKey::new(
                format!("project://{shader}"),
                defines.iter().map(|define| (*define).to_owned()).collect(),
            )
        })
        .collect()
}

/// The project shaders the editor draws with.
fn editor_library(project: &Path) -> ShaderLibrary {
    let bytes = ProjectImportStore::open(project)
        .unwrap()
        .read_shader_library(&ImportTarget::editor())
        .unwrap()
        .expect("the import published a shader library");
    ShaderLibrary::decode(&bytes).unwrap()
}

fn variants(library: &ShaderLibrary) -> BTreeSet<VariantKey> {
    library.iter().map(|(key, _)| key.clone()).collect()
}

/// Why the editor's last import could not compile `asset`, if it could not.
fn compile_failure(project: &Path, asset: AssetId) -> Option<String> {
    let store = ProjectImportStore::open(project).unwrap();
    let manifest = store.manifest(&ImportTarget::editor()).unwrap();
    match &manifest.compiled_output(asset).expect("the asset was compiled").state {
        CompiledOutputState::Failed { message, .. } => Some(message.clone()),
        _ => None,
    }
}

#[test]
fn an_unlit_material_shader_compiles_the_wgsl_it_names_as_a_surface() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let surface = project.path().join("assets/surface.wgsl");
    let descriptor = project.path().join("assets/surface.acaciadata");
    std::fs::write(&surface, unlit_provider("1.0")).unwrap();
    let service = support::import_service(
        project.path(),
        ImportTarget::editor(),
        &["acacia-rendering", "acacia-rendering3d"],
    );

    // Nothing declares it a surface yet, so it lacks the engine's types.
    let shader = service.import_file(&surface).unwrap().asset_id;
    let failure = compile_failure(project.path(), shader).expect("a provider alone is no shader");
    assert!(failure.contains("VertexOutput"), "{failure}");

    std::fs::write(&descriptor, UNLIT_DESCRIPTOR).unwrap();
    let material = service.import_file(&descriptor).unwrap().asset_id;
    for asset in [shader, material] {
        assert_eq!(compile_failure(project.path(), asset), None);
    }
    let first = editor_library(project.path());
    let expected = contract_variants(shader, SurfaceShaderKind::Unlit);
    assert_eq!(variants(&first), expected);

    std::fs::write(&surface, unlit_provider("0.5")).unwrap();
    service.import_file(&surface).unwrap();
    let edited = editor_library(project.path());
    assert_eq!(variants(&edited), expected);
    for key in &expected {
        assert_ne!(edited.package(key).unwrap(), first.package(key).unwrap(), "{key:?}");
    }

    // A broken edit fails the shader and its material, and keeps drawing the
    // last variants that compiled.
    std::fs::write(&surface, unlit_provider("missing_scale")).unwrap();
    service.import_file(&surface).unwrap();
    for asset in [shader, material] {
        assert!(compile_failure(project.path(), asset).is_some());
    }
    assert_eq!(
        editor_library(project.path()).encode().unwrap(),
        edited.encode().unwrap()
    );
    service.shutdown().unwrap();
}

#[test]
fn a_surface_material_without_the_3d_package_names_the_package_it_needs() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let surface = project.path().join("assets/surface.wgsl");
    let descriptor = project.path().join("assets/surface.acaciadata");
    std::fs::write(&surface, unlit_provider("1.0")).unwrap();
    std::fs::write(&descriptor, UNLIT_DESCRIPTOR).unwrap();
    let service = support::import_service(project.path(), ImportTarget::editor(), &["acacia-rendering"]);
    let shader = service.import_file(&surface).unwrap().asset_id;
    service.import_file(&descriptor).unwrap();
    let failure = compile_failure(project.path(), shader).expect("the surface has no contract");
    assert!(
        failure.contains("requires the 'acacia-rendering3d' engine package"),
        "{failure}"
    );
    service.shutdown().unwrap();
}

/// Import a graph whose `master` output takes a constant color on `port`,
/// then edit the color. Each import publishes all `count` variants of `kind`'s
/// contract for the shader the graph compiles to.
fn a_graph_publishes_every_variant(master: &str, port: &str, kind: SurfaceShaderKind, count: usize) {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let path = project.path().join("assets/surface.acaciadata");
    let graph = GraphId::new();
    let service = support::import_service(
        project.path(),
        ImportTarget::editor(),
        &["acacia-graph", "acacia-rendering", "acacia-rendering3d"],
    );
    let import = |color| {
        std::fs::write(&path, color_output_graph(graph, master, port, color).source_bytes()).unwrap();
        service.import_file(&path).unwrap().asset_id
    };

    let shader = import([0.2, 0.4, 0.8, 1.0]);
    let store = ProjectImportStore::open(project.path()).unwrap();
    assert_eq!(
        store.registry().lookup(shader).unwrap().type_name(),
        "acacia.shader.shader"
    );
    let material = store
        .registry()
        .lookup_by_path("assets/surface.acaciadata#graph/material.acaciadata")
        .expect("the graph publishes a material shader")
        .id();
    for asset in [shader, material] {
        assert_eq!(compile_failure(project.path(), asset), None);
    }
    let first = editor_library(project.path());
    let expected = contract_variants(shader, kind);
    assert_eq!(expected.len(), count);
    assert_eq!(variants(&first), expected);

    assert_eq!(import([0.8, 0.4, 0.2, 1.0]), shader);
    let edited = editor_library(project.path());
    assert_eq!(variants(&edited), expected);
    for key in &expected {
        assert_ne!(edited.package(key).unwrap(), first.package(key).unwrap(), "{key:?}");
    }
    service.shutdown().unwrap();
}

#[test]
fn a_pbr_shader_graph_publishes_every_pbr_variant_and_an_edit_replaces_them() {
    a_graph_publishes_every_variant(Keys::NODE_OUTPUT_PBR, Keys::PORT_PBR_ALBEDO, SurfaceShaderKind::Pbr, 32);
}

#[test]
fn an_unlit_shader_graph_publishes_every_unlit_variant_and_an_edit_replaces_them() {
    a_graph_publishes_every_variant(
        Keys::NODE_OUTPUT_UNLIT,
        Keys::PORT_UNLIT_COLOR,
        SurfaceShaderKind::Unlit,
        2,
    );
}

/// A graph's shader carries the bodies of the subgraphs it uses, so an edit
/// to a subgraph compiles the surface and the material of each graph using it
/// again.
#[test]
fn editing_a_subgraph_compiles_the_surface_of_the_graph_using_it_again() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let subgraph_path = project.path().join("assets/scale.acaciadata");
    let graph_path = project.path().join("assets/surface.acaciadata");
    let subgraph_id = GraphId::new();
    std::fs::write(&subgraph_path, scale_subgraph(subgraph_id, 3.0).source_bytes()).unwrap();
    let service = support::import_service(
        project.path(),
        ImportTarget::editor(),
        &["acacia-graph", "acacia-rendering", "acacia-rendering3d"],
    );
    let subgraph = service.import_file(&subgraph_path).unwrap().asset_id;
    std::fs::write(&graph_path, using_subgraph(subgraph).source_bytes()).unwrap();
    let shader = service.import_file(&graph_path).unwrap().asset_id;
    let material = ProjectImportStore::open(project.path())
        .unwrap()
        .registry()
        .lookup_by_path("assets/surface.acaciadata#graph/material.acaciadata")
        .expect("the graph publishes a material shader")
        .id();
    let expected = contract_variants(shader, SurfaceShaderKind::Unlit);
    let compiled_material = || {
        ProjectImportStore::open(project.path())
            .unwrap()
            .read_output(&ImportTarget::editor(), material)
            .unwrap()
            .expect("the material compiled")
    };
    for asset in [shader, material] {
        assert_eq!(compile_failure(project.path(), asset), None);
    }
    let first = editor_library(project.path());
    let first_material = compiled_material();
    assert_eq!(variants(&first), expected);

    std::fs::write(&subgraph_path, scale_subgraph(subgraph_id, 7.0).source_bytes()).unwrap();
    assert!(service.import_file(&subgraph_path).unwrap().executed);
    for asset in [shader, material] {
        assert_eq!(compile_failure(project.path(), asset), None);
    }
    let edited = editor_library(project.path());
    assert_eq!(variants(&edited), expected);
    for key in &expected {
        assert_ne!(edited.package(key).unwrap(), first.package(key).unwrap(), "{key:?}");
    }
    assert_ne!(compiled_material(), first_material);
    service.shutdown().unwrap();
}
