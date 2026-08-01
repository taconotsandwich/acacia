#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::Importer;

    fn model_dependency(reference: &str, source: &Path) -> ModelDependency {
        ModelDependency {
            reference: reference.to_string(),
            source_relative_path: PathBuf::from(reference),
            source_path: source.to_path_buf(),
            kind: StagedDependencyKind::Texture,
        }
    }

    #[cfg(feature = "import-worker-fixtures")]
    fn fixture_import_service(project: &Path) -> ProjectImportService {
        let worker = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
        let target = ImportTarget::default();
        ProjectImportService::open_with_worker(
            project,
            HostPluginRole::Client,
            &target,
            Path::new(&worker),
        )
        .expect("start project fixture import worker")
    }

    #[test]
    fn stage_external_model_with_dependencies_copies_source_and_dependencies() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("Hero Model.fbx");
        let texture_dir = external.path().join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        let texture = texture_dir.join("albedo.png");
        std::fs::write(&source, b"fbx").expect("write fbx");
        std::fs::write(&texture, b"png").expect("write texture");

        let source = source.canonicalize().expect("source canonical");
        let source_dir = source.parent().expect("source parent");
        let dependencies = vec![model_dependency(
            "textures/albedo.png",
            &source_dir.join("textures/albedo.png"),
        )];

        let staged = stage_external_model_with_dependencies(project.path(), &source, &dependencies)
            .expect("stage model");

        assert!(staged.staged_path.exists());
        assert!(staged
            .staged_path
            .ends_with("assets/imported/Hero_Model/Hero Model.fbx"));
        assert_eq!(staged.staged_dependencies.len(), 1);
        assert_eq!(
            staged.staged_dependencies[0].reference,
            "textures/albedo.png"
        );
        assert_eq!(
            staged.staged_dependencies[0].source_relative_path,
            Path::new("textures/albedo.png")
        );
        assert_eq!(
            staged.staged_dependencies[0].kind,
            StagedDependencyKind::Texture
        );
        assert!(staged.staged_dependencies[0]
            .staged_path
            .ends_with("assets/imported/Hero_Model/textures/albedo.png"));
    }

    #[test]
    fn staging_rejects_missing_unsafe_and_colliding_dependencies() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("Hero.fbx");
        let first = external.path().join("first.png");
        let texture_dir = external.path().join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        let collision_source = texture_dir.join("image.png");
        std::fs::write(&source, b"fbx").expect("write fbx");
        std::fs::write(&first, b"first").expect("write first dependency");
        std::fs::write(&collision_source, b"image").expect("write collision dependency");
        let source = source.canonicalize().expect("source canonical");

        let missing = vec![model_dependency(
            "missing.png",
            &external.path().join("missing.png"),
        )];
        assert!(stage_external_model_with_dependencies(project.path(), &source, &missing).is_err());

        let unsafe_reference = vec![model_dependency("../first.png", &first)];
        assert!(
            stage_external_model_with_dependencies(project.path(), &source, &unsafe_reference)
                .is_err()
        );

        let collision = vec![
            model_dependency("textures/image.png", &collision_source),
            model_dependency("textures//image.png", &collision_source),
        ];
        assert!(
            stage_external_model_with_dependencies(project.path(), &source, &collision).is_err()
        );
    }

    #[test]
    fn dependency_references_outside_the_source_directory_are_rejected() {
        let source_dir = tempfile::tempdir().expect("source tempdir");
        let outside = tempfile::tempdir().expect("outside tempdir");

        assert!(
            source_relative_path(source_dir.path(), &outside.path().join("image.png")).is_err()
        );
    }

    #[test]
    fn stage_external_model_rejects_unsupported_extension() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("image.png");
        std::fs::write(&source, b"png").expect("write source");

        let error = stage_external_model(project.path(), &source)
            .expect_err("a non-model extension must be rejected");

        assert_eq!(
            error.to_string(),
            format!(
                "expected a .fbx, .gltf, .glb, or .obj file: {}",
                source.display()
            )
        );
    }

    #[test]
    fn model_import_settings_are_complete_and_include_texture_keys() {
        let mut textures = BTreeMap::new();
        textures.insert(
            "textures/albedo.png".to_string(),
            "project://assets/imported/Hero/textures/albedo.png".to_string(),
        );

        let schema = acacia_gltf::GltfImporter.settings_schema();
        let settings =
            model_import_settings(&schema.defaults(), &textures).expect("model settings");

        schema.validate(&settings).expect("complete settings");
        assert_eq!(
            settings.get("generate_node"),
            schema.defaults().get("generate_node")
        );
        assert!(matches!(
            settings.get("textures"),
            Some(ImporterSettingValue::Table(values))
                if values.get("textures/albedo.png")
                    == Some(&ImporterSettingValue::String(
                        "project://assets/imported/Hero/textures/albedo.png".to_string()
                    ))
        ));
    }

    #[cfg(feature = "import-worker-fixtures")]
    fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let json_bytes = json.as_bytes();
        let json_pad = (json_bytes.len() + 3) & !3;
        let mut json_chunk = json_bytes.to_vec();
        json_chunk.resize(json_pad, 0x20);

        let bin_pad = (bin.len() + 3) & !3;
        let mut bin_chunk = bin.to_vec();
        bin_chunk.resize(bin_pad, 0x00);

        let total = 12 + 8 + json_pad + 8 + bin_pad;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_pad as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&json_chunk);
        out.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin_chunk);
        out
    }

    #[cfg(feature = "import-worker-fixtures")]
    fn triangle_glb() -> Vec<u8> {
        let mut bin = Vec::new();
        for index in [0u16, 1, 2] {
            bin.extend_from_slice(&index.to_le_bytes());
        }
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let pos_off = bin.len();
        for position in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for component in position {
                bin.extend_from_slice(&component.to_le_bytes());
            }
        }

        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_off},"byteLength":36}}],
"buffers":[{{"byteLength":{}}}]}}"#,
            bin.len()
        );
        glb(&json, &bin)
    }

    #[test]
    #[cfg(feature = "import-worker-fixtures")]
    fn import_model_rejects_a_service_for_another_project() {
        let external = tempfile::tempdir().expect("external tempdir");
        let service_project = tempfile::tempdir().expect("service project tempdir");
        let requested_project = tempfile::tempdir().expect("requested project tempdir");
        std::fs::write(
            service_project.path().join("acacia.toml"),
            "[project]\nname = \"service-project\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-import-gltf\"]\n",
        )
        .expect("write project manifest");
        let source = external.path().join("tri.glb");
        std::fs::write(&source, triangle_glb()).expect("write glb");
        let import_service = fixture_import_service(service_project.path());

        let error =
            cmd_import_model_with_service(requested_project.path(), &source, &import_service)
                .expect_err("a service for another project must be rejected");

        assert!(error.to_string().contains("service project root"));
    }

    #[test]
    #[cfg(feature = "import-worker-fixtures")]
    fn import_model_publishes_fragments_to_the_project_import_store() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-import-gltf\"]\n",
        )
        .expect("write project manifest");
        let source = external.path().join("tri.glb");
        std::fs::write(&source, triangle_glb()).expect("write glb");

        let import_service = fixture_import_service(project.path());
        let report = cmd_import_model_with_service(project.path(), &source, &import_service)
            .expect("import triangle glb");
        assert!(report.staged_path.exists());

        let store = acacia_asset::ProjectImportStore::open(project.path())
            .expect("project import store opens");
        let node_entry = store
            .registry()
            .all_entries()
            .iter()
            .find(|entry| entry.path().ends_with("#node.acacia"))
            .expect("the model import registers a node sub-asset by fragment path")
            .clone();

        let target = acacia_asset::ImportTarget::default();
        let expected = store
            .output_path(&target, node_entry.id())
            .expect("node output resolves")
            .expect("node output exists in the active generation");
        assert!(
            expected.exists(),
            "the node fragment must land in the project import store at {}",
            expected.display()
        );
        assert!(
            store.manifest(&target).is_some(),
            "the active generation must contain the target manifest"
        );
    }

    #[test]
    #[cfg(feature = "import-worker-fixtures")]
    #[ignore = "set ACACIA_TEST_FBX=/absolute/path/to/external.fbx to run this against a real DCC-authored file"]
    fn import_external_fbx_from_env_path() {
        let source = std::env::var("ACACIA_TEST_FBX").expect("ACACIA_TEST_FBX must be set");
        let project = tempfile::tempdir().expect("project tempdir");
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"external-fbx\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-import-fbx\", \"acacia-animation3d\"]\n",
        )
        .expect("write project manifest");

        let import_service = fixture_import_service(project.path());
        let report =
            cmd_import_model_with_service(project.path(), Path::new(&source), &import_service)
                .expect("import external fbx");

        assert!(report.staged_path.exists());
        let store = acacia_asset::ProjectImportStore::open(project.path())
            .expect("external import should publish the project store");
        assert!(store.generation_sha256().is_some());
        assert!(store
            .manifest(&acacia_asset::ImportTarget::default())
            .is_some());
    }
}
