use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_asset::{
    hash_file, AssetKey, ImportTarget, ImporterSettingValue, ManifestOutput, ProjectImportStore,
};
use acacia_import_cli::cmd_import_model_with_service;
use acacia_loader::{AssetLoader as _, LoadContext};
use acacia_mesh::MeshLoader;

use super::support::{reviewed_model_source, worker_service, TestDirectory};

const MODEL_KEY: &str = "project://assets/imported/reviewed-textured/reviewed-textured.gltf";
const TEXTURE_KEY: &str = "project://assets/imported/reviewed-textured/textures/reviewed-red.png";

#[test]
fn real_worker_textured_gltf_matches_the_hand_authored_projection() {
    let project =
        TestDirectory::project("supported-gltf", &["acacia-render", "acacia-import-gltf"]);
    let service = worker_service(project.path());
    let source = reviewed_model_source();

    let report = cmd_import_model_with_service(project.path(), &source.gltf, &service)
        .expect("real worker must import the reviewed textured glTF");
    service.finish();
    assert_eq!(
        report.source_path,
        source
            .gltf
            .canonicalize()
            .expect("canonical reviewed source")
    );
    assert_eq!(
        report.staged_path,
        project
            .assets()
            .join("imported/reviewed-textured/reviewed-textured.gltf")
    );
    assert_eq!(
        hash_file(&report.source_path).expect("hash reviewed model source"),
        hash_file(&report.staged_path).expect("hash staged model source"),
        "staging must preserve the exact primary source bytes"
    );
    assert_eq!(
        staged_dependency_projection(&report),
        BTreeMap::from([
            (
                "reviewed-geometry.bin".to_string(),
                (
                    "reviewed-geometry.bin".to_string(),
                    "imported/reviewed-textured/reviewed-geometry.bin".to_string(),
                    hash_file(&source.geometry)
                        .expect("hash reviewed geometry")
                        .to_string(),
                ),
            ),
            (
                "textures/reviewed-red.png".to_string(),
                (
                    "textures/reviewed-red.png".to_string(),
                    "imported/reviewed-textured/textures/reviewed-red.png".to_string(),
                    hash_file(&source.texture)
                        .expect("hash reviewed texture")
                        .to_string(),
                ),
            ),
        ])
    );
    assert_eq!(
        report.imported_texture_ids.len(),
        1,
        "the one external image is imported exactly once"
    );

    let target = ImportTarget::default();
    let store = ProjectImportStore::open(project.path()).expect("open published import store");
    let registry = store.registry();
    let model_key = AssetKey::parse(MODEL_KEY).expect("reviewed model key");
    let texture_key = AssetKey::parse(TEXTURE_KEY).expect("reviewed texture key");
    let model_entry = registry
        .lookup_by_key(&model_key)
        .expect("reviewed model registry entry");
    let texture_entry = registry
        .lookup_by_key(&texture_key)
        .expect("reviewed texture registry entry");
    let texture_id = report.imported_texture_ids[0];
    assert_eq!(model_entry.id(), report.asset_id);
    assert_eq!(model_entry.type_name(), "Mesh");
    assert_eq!(texture_entry.id(), texture_id);
    assert_eq!(texture_entry.type_name(), "Texture");
    assert_eq!(
        model_entry
            .importer()
            .expect("model importer binding")
            .settings()
            .get("textures")
            .and_then(ImporterSettingValue::as_table)
            .and_then(|textures| textures.get("textures/reviewed-red.png"))
            .and_then(ImporterSettingValue::as_str),
        Some(TEXTURE_KEY),
        "the texture reference maps to the exact staged texture key"
    );

    let manifest = store.manifest(&target).expect("default target manifest");
    let model_record = manifest.get(&model_key).expect("model import record");
    let texture_record = manifest.get(&texture_key).expect("texture import record");
    assert_source_identity(model_record, &report.staged_path, project.path());
    assert_dependency_graph(model_record, texture_record, texture_id);
    assert_output_projection(model_record);
    assert_all_object_digests(&store, model_record.outputs.iter());
    assert_all_object_digests(&store, texture_record.outputs.iter());
    assert_eq!(
        texture_record
            .outputs
            .iter()
            .map(|output| (output.subasset.as_deref(), output.type_name.as_str()))
            .collect::<Vec<_>>(),
        [(None, "Texture")]
    );
    let texture_bytes = store
        .read_output(&target, texture_id)
        .expect("read reviewed texture")
        .expect("reviewed texture output");
    assert_eq!(
        texture_bytes.get(..4),
        Some(b"ATEX".as_slice()),
        "the reviewed texture key resolves to the baked texture container"
    );

    assert_material_projection(&store, &target, model_record, texture_id);
    assert_hierarchy_projection(&store, &target, model_record);
    assert_mesh_projection(&store, &target, report.asset_id);
}

fn staged_dependency_projection(
    report: &acacia_import_cli::ImportModelReport,
) -> BTreeMap<String, (String, String, String)> {
    report
        .staged_dependencies
        .iter()
        .map(|dependency| {
            let expected_kind = match dependency.reference.as_str() {
                "reviewed-geometry.bin" => acacia_import_cli::StagedDependencyKind::Auxiliary,
                "textures/reviewed-red.png" => acacia_import_cli::StagedDependencyKind::Texture,
                other => panic!("unexpected reviewed dependency `{other}`"),
            };
            assert_eq!(dependency.kind, expected_kind);
            assert_eq!(
                hash_file(&dependency.source_path).expect("hash dependency source"),
                hash_file(&dependency.staged_path).expect("hash staged dependency"),
                "staging must preserve the exact dependency bytes"
            );
            let staged = dependency
                .staged_path
                .strip_prefix(
                    report
                        .staged_path
                        .ancestors()
                        .nth(3)
                        .expect("staged model lives below the project asset root"),
                )
                .expect("dependency shares the staged asset root");
            (
                dependency.reference.clone(),
                (
                    path_text(&dependency.source_relative_path),
                    path_text(staged),
                    hash_file(&dependency.source_path)
                        .expect("hash reviewed dependency")
                        .to_string(),
                ),
            )
        })
        .collect()
}

fn assert_source_identity(
    record: &acacia_asset::ImportRecord,
    staged_model: &Path,
    project: &Path,
) {
    assert_eq!(
        record.action.primary().source_key().as_str(),
        MODEL_KEY,
        "primary source key is hand-authored"
    );
    assert_eq!(
        record.action.primary().content_sha256(),
        &hash_file(staged_model).expect("hash staged model")
    );
    let expected = BTreeMap::from([
        (
            "project://assets/imported/reviewed-textured/reviewed-geometry.bin".to_string(),
            hash_file(&project.join("assets/imported/reviewed-textured/reviewed-geometry.bin"))
                .expect("hash staged geometry")
                .to_string(),
        ),
        (
            TEXTURE_KEY.to_string(),
            hash_file(&project.join("assets/imported/reviewed-textured/textures/reviewed-red.png"))
                .expect("hash staged texture")
                .to_string(),
        ),
    ]);
    let actual = record
        .action
        .source_inputs()
        .iter()
        .map(|input| {
            assert!(
                !input.is_claimed(),
                "model dependencies are observed inputs, not claimed outputs"
            );
            (
                input.source_key().to_string(),
                input
                    .content_sha256()
                    .expect("local model input has an exact digest")
                    .to_string(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(actual, expected);
}

fn assert_dependency_graph(
    model: &acacia_asset::ImportRecord,
    texture: &acacia_asset::ImportRecord,
    texture_id: acacia_core::AssetId,
) {
    assert_eq!(model.action.asset_dependencies().len(), 1);
    let dependency = &model.action.asset_dependencies()[0];
    assert_eq!(dependency.asset_id(), texture_id);
    assert_eq!(
        dependency.references(),
        ["project://assets/imported/reviewed-textured/textures/reviewed-red.png"]
    );
    assert_eq!(
        dependency.object_sha256(),
        Some(&texture.outputs[0].object_sha256)
    );

    let mesh = output(model, None);
    let material = output(model, Some("material/0.acaciadata"));
    let node = output(model, Some("node.acacia"));
    assert_eq!(mesh.dependencies, [texture_id]);
    assert_eq!(material.dependencies, [texture_id]);
    let actual_node_dependencies = node
        .dependencies
        .iter()
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        actual_node_dependencies,
        BTreeSet::from([mesh.asset_id.to_string(), material.asset_id.to_string()]),
        "the node depends on its exact mesh and material"
    );
}

fn assert_output_projection(record: &acacia_asset::ImportRecord) {
    let mut actual = record
        .outputs
        .iter()
        .map(|output| (output.subasset.clone(), output.type_name.clone()))
        .collect::<Vec<_>>();
    actual.sort();
    assert_eq!(
        actual,
        [
            (None, "Mesh".to_string()),
            (
                Some("material/0.acaciadata".to_string()),
                "PbrMaterial".to_string(),
            ),
            (Some("node.acacia".to_string()), "Node".to_string()),
        ]
    );
}

fn assert_all_object_digests<'a>(
    store: &ProjectImportStore,
    outputs: impl Iterator<Item = &'a ManifestOutput>,
) {
    for output in outputs {
        assert_eq!(
            hash_file(&store.object_path(&output.object_sha256)).expect("hash published object"),
            output.object_sha256,
            "manifest digest must equal independently re-read object bytes for {:?}",
            output.subasset
        );
    }
}

fn assert_mesh_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    mesh_id: acacia_core::AssetId,
) {
    let bytes = store
        .read_output(target, mesh_id)
        .expect("read reviewed mesh")
        .expect("reviewed mesh output");
    let mut context = LoadContext::new(mesh_id);
    context.extension = Some("mesh".to_string());
    let mesh = MeshLoader
        .load(&bytes, &mut context)
        .expect("decode public mesh output");
    assert_eq!(
        mesh.positions,
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    );
    assert_eq!(mesh.indices, [0, 1, 2]);
    assert_eq!(mesh.uvs, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    assert_eq!(mesh.uv_sets.as_slice(), std::slice::from_ref(&mesh.uvs));
    assert_eq!(mesh.bounds.min, [0.0, 0.0, 0.0]);
    assert_eq!(mesh.bounds.max, [1.0, 1.0, 0.0]);
    assert!(mesh.lods.is_empty());
}

fn assert_material_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    record: &acacia_asset::ImportRecord,
    texture_id: acacia_core::AssetId,
) {
    let material = output(record, Some("material/0.acaciadata"));
    let bytes = store
        .read_output(target, material.asset_id)
        .expect("read reviewed material")
        .expect("reviewed material output");
    let text = String::from_utf8(bytes).expect("material is UTF-8 TOML");
    let texture_line = format!("albedo_texture = \"{texture_id}\"");
    for expected in [
        "type = \"acacia.material.pbr\"",
        "base_color = [0.25, 0.5, 0.75, 1.0]",
        "metallic = 0.125",
        "roughness = 0.625",
        texture_line.as_str(),
    ] {
        assert!(
            text.lines().any(|line| line == expected),
            "material is missing exact line `{expected}`:\n{text}"
        );
    }
}

fn assert_hierarchy_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    record: &acacia_asset::ImportRecord,
) {
    let node_output = output(record, Some("node.acacia"));
    let bytes = store
        .read_output(target, node_output.asset_id)
        .expect("read reviewed node")
        .expect("reviewed node output");
    let file = acacia_node::binary::read_binary(&bytes).expect("decode public node binary");
    let names = file
        .nodes
        .iter()
        .map(|node| (node.id, node.name.as_str()))
        .collect::<BTreeMap<_, _>>();
    let actual = file
        .nodes
        .iter()
        .map(|node| {
            (
                node.name.as_str(),
                node.parent
                    .map(|parent| names.get(&parent).copied().expect("known node parent")),
                node.components.len(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            ("reviewed-textured", None, 0),
            ("ReviewedRoot", Some("reviewed-textured"), 0),
            ("ReviewedTriangle", Some("ReviewedRoot"), 2),
        ]
    );
}

fn output<'a>(
    record: &'a acacia_asset::ImportRecord,
    subasset: Option<&str>,
) -> &'a ManifestOutput {
    record
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == subasset)
        .unwrap_or_else(|| panic!("missing output {subasset:?}"))
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
