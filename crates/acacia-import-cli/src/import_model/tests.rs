#[cfg(test)]
mod tests {
    use super::*;

    fn model_reference(reference: &str, source: &Path) -> ModelReference {
        ModelReference {
            reference: reference.to_string(),
            source_path: source.to_path_buf(),
        }
    }

    #[test]
    fn stage_external_model_with_references_copies_source_and_sidecars() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("Hero Model.fbx");
        let texture_dir = external.path().join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        let texture = texture_dir.join("albedo.png");
        std::fs::write(&source, b"fbx").expect("write fbx");
        std::fs::write(&texture, b"png").expect("write texture");

        let source = source.canonicalize().expect("source canonical");
        let source_dir = source.parent().unwrap();
        let references = vec![
            model_reference(
                "textures/albedo.png",
                &source_dir.join("textures/albedo.png"),
            ),
            model_reference("missing.png", &source_dir.join("missing.png")),
        ];

        let staged = stage_external_model_with_references(
            project.path(),
            ModelFormat::Fbx,
            &source,
            &references,
        )
        .expect("stage model");

        assert!(staged.staged_path.exists());
        assert!(staged
            .staged_path
            .ends_with("assets/imported/Hero_Model/Hero Model.fbx"));
        assert_eq!(staged.staged_sidecars.len(), 1);
        assert_eq!(staged.staged_sidecars[0].reference, "textures/albedo.png");
        assert!(staged.staged_sidecars[0]
            .staged_path
            .ends_with("assets/imported/Hero_Model/textures/albedo.png"));
        assert_eq!(staged.missing_sidecars, vec!["missing.png"]);
    }

    #[test]
    fn stage_external_model_rejects_unsupported_extension() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("image.png");
        std::fs::write(&source, b"png").expect("write source");

        let result = stage_external_model(project.path(), &source);

        assert!(result.is_err());
    }

    #[test]
    fn write_model_import_settings_uses_stable_texture_paths() {
        let project = tempfile::tempdir().expect("project tempdir");
        let staged = project.path().join("assets/imported/Hero/Hero.fbx");
        std::fs::create_dir_all(staged.parent().unwrap()).expect("stage dir");
        std::fs::write(&staged, b"fbx").expect("fbx");

        let mut textures = BTreeMap::new();
        textures.insert(
            "textures/albedo.png".to_string(),
            "project://assets/imported/Hero/textures/albedo.png".to_string(),
        );

        write_model_import_settings(&staged, &textures).expect("write settings");

        let text = std::fs::read_to_string(staged.with_extension("fbximport")).unwrap();
        assert!(text.contains("textures/albedo.png"));
        assert!(text.contains("project://assets/imported/Hero/textures/albedo.png"));
        assert!(!text.contains("550e8400-e29b-41d4-a716-446655440000"));
    }

    #[test]
    fn write_model_import_settings_targets_the_gltf_sidecar() {
        let project = tempfile::tempdir().expect("project tempdir");
        let staged = project.path().join("assets/imported/scene/scene.gltf");
        std::fs::create_dir_all(staged.parent().unwrap()).expect("stage dir");
        std::fs::write(&staged, b"{}").expect("gltf");

        let mut textures = BTreeMap::new();
        textures.insert(
            "textures/wood.png".to_string(),
            "project://assets/imported/scene/textures/wood.png".to_string(),
        );

        write_model_import_settings(&staged, &textures).expect("write settings");

        assert!(staged.with_extension("gltfimport").exists());
        assert!(!staged.with_extension("fbximport").exists());
    }

    #[test]
    fn model_import_settings_texture_references_collects_material_paths() {
        let external = tempfile::tempdir().expect("external tempdir");
        let settings = external.path().join("Hero.fbximport");
        std::fs::write(
            &settings,
            r#"
[materials.Body]
albedo_texture = "textures/body.png"
normal_texture = "project://assets/shared/body-normal.png"
alpha_texture = "550e8400-e29b-41d4-a716-446655440000"

[materials.Hair]
albedo_texture = "textures/hair.png"
"#,
        )
        .expect("write settings");

        let references = model_import_settings_texture_references(&settings).expect("references");

        assert_eq!(
            references,
            vec![
                "textures/body.png".to_string(),
                "textures/hair.png".to_string()
            ]
        );
    }

    /// GLB container framing, mirroring the acacia-gltf import tests: JSON
    /// chunk padded with spaces, BIN chunk padded with zeros.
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
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
        out.extend_from_slice(&json_chunk);
        out.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
        out.extend_from_slice(&bin_chunk);
        out
    }

    /// The smallest model the real glTF importer accepts: one indexed triangle.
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

    /// `import-model` must write fragment sub-assets and the import manifest
    /// into the editor-facing import cache — the exact location every
    /// editor-side reader resolves through `project_import_cache_dir` — and
    /// not into the build cache at `.acacia-cache/<profile>`. Runs the real
    /// CLI code path end to end against a temp project.
    #[test]
    fn import_model_writes_fragments_to_the_editor_import_cache() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-import-gltf\"]\n",
        )
        .expect("write project manifest");
        let source = external.path().join("tri.glb");
        std::fs::write(&source, triangle_glb()).expect("write glb");

        let report = cmd_import_model(project.path(), &source).expect("import triangle glb");
        assert!(report.staged_path.exists());

        let registry_text = std::fs::read_to_string(project.path().join("assets.registry"))
            .expect("registry persisted");
        let registry =
            acacia_asset::AssetRegistry::from_toml(&registry_text).expect("registry parses");
        let node_entry = registry
            .all_entries()
            .iter()
            .find(|entry| entry.path.ends_with("#node.acacia"))
            .expect("the model import registers a node sub-asset by fragment path")
            .clone();

        let target = acacia_asset::ImportTarget::default();
        let expected = acacia_asset::target_cache_path(
            &project_import_cache_dir(project.path()),
            &target,
            node_entry.id,
        );
        assert!(
            expected.exists(),
            "the node fragment must land in the editor import cache at {}",
            expected.display()
        );
        assert!(
            acacia_asset::project_import_manifest_path(project.path()).exists(),
            "the import manifest must land in the editor import cache"
        );
        assert!(
            !project
                .path()
                .join(".acacia-cache")
                .join(target.cache_key())
                .exists(),
            "import-model must not write into the build cache layout"
        );
    }

    #[test]
    #[ignore = "set ACACIA_TEST_FBX=/absolute/path/to/external.fbx to run this against a real DCC-authored file"]
    fn import_external_fbx_from_env_path() {
        let source = std::env::var("ACACIA_TEST_FBX").expect("ACACIA_TEST_FBX must be set");
        let project = tempfile::tempdir().expect("project tempdir");

        let report =
            cmd_import_model(project.path(), Path::new(&source)).expect("import external fbx");

        assert!(report.staged_path.exists());
        assert!(
            project.path().join("assets.registry").exists(),
            "external import should persist the asset registry"
        );
        assert!(
            acacia_asset::project_import_manifest_path(project.path()).exists(),
            "external import should persist the import manifest"
        );
    }

    #[test]
    #[ignore = "set ACACIA_LAPWING_DATA_ZIP=/absolute/path/to/LapwingData_1.0.10.zip or ACACIA_LAPWING_DATA_DIR=/absolute/path/to/LapwingData_1.0.10"]
    fn import_lapwing_purchase_data_with_path_materials() {
        let work = tempfile::tempdir().expect("work tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = prepare_lapwing_dogfood_source(work.path());

        let report = cmd_import_model(project.path(), &source.join("Lapwing.fbx"))
            .expect("import lapwing dogfood source");
        assert_eq!(report.staged_sidecars.len(), 5);
        assert_eq!(report.imported_sidecar_ids.len(), 5);

        let staged_settings = report.staged_path.with_extension("fbximport");
        let settings = std::fs::read_to_string(staged_settings).expect("read staged settings");
        assert!(settings.contains("albedo_texture = \"textures/LapwingHair.png\""));
        assert!(settings.contains(
            "\"textures/LapwingHair.png\" = \"project://assets/imported/Lapwing/textures/LapwingHair.png\""
        ));

        let registry_before =
            std::fs::read_to_string(project.path().join("assets.registry")).expect("registry");
        let second = cmd_import_model(project.path(), &source.join("Lapwing.fbx"))
            .expect("second import should be stable");
        assert_eq!(second.asset_id, report.asset_id);
        let registry_after =
            std::fs::read_to_string(project.path().join("assets.registry")).expect("registry");
        assert_eq!(registry_before, registry_after);

        assert!(registry_after.contains("#skin/0.acskin"));
        assert!(registry_after.contains("#morph/0.acmorph"));
        assert!(registry_after.contains("#material/0.acaciadata"));
    }

    fn prepare_lapwing_dogfood_source(work: &Path) -> PathBuf {
        let data_root = lapwing_data_root(work);
        let source = work.join("LapwingDogfood");
        let texture_dir = source.join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        std::fs::copy(
            data_root.join("fbx/Lapwing.fbx"),
            source.join("Lapwing.fbx"),
        )
        .expect("copy fbx");

        convert_psd_to_png(
            &data_root.join("texture/LapwingBody.psd"),
            &texture_dir.join("LapwingBody.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapwingHair.psd"),
            &texture_dir.join("LapwingHair.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapwingClothes.psd"),
            &texture_dir.join("LapwingClothes.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapBagShoes.psd"),
            &texture_dir.join("LapBagShoes.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapUnder.psd"),
            &texture_dir.join("LapUnder.png"),
        );
        std::fs::write(source.join("Lapwing.fbximport"), lapwing_fbximport())
            .expect("write fbximport");
        source
    }

    fn lapwing_data_root(work: &Path) -> PathBuf {
        if let Ok(path) = std::env::var("ACACIA_LAPWING_DATA_DIR") {
            return PathBuf::from(path);
        }
        let zip = std::env::var("ACACIA_LAPWING_DATA_ZIP")
            .expect("ACACIA_LAPWING_DATA_ZIP or ACACIA_LAPWING_DATA_DIR must be set");
        let extract = work.join("extract");
        std::fs::create_dir_all(&extract).expect("extract dir");
        let status = std::process::Command::new("unzip")
            .arg("-q")
            .arg(zip)
            .arg("-d")
            .arg(&extract)
            .status()
            .expect("run unzip");
        assert!(status.success(), "unzip must succeed");
        extract.join("LapwingData_1.0.10")
    }

    fn convert_psd_to_png(source: &Path, destination: &Path) {
        let status = std::process::Command::new("sips")
            .arg("-s")
            .arg("format")
            .arg("png")
            .arg(source)
            .arg("--out")
            .arg(destination)
            .status()
            .expect("run sips");
        assert!(status.success(), "sips must convert {}", source.display());
    }

    fn lapwing_fbximport() -> &'static str {
        r#"flip_uv_v = true
material_pipeline = "unlit"

[materials.LapBody]
albedo_texture = "textures/LapwingBody.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapEye]
albedo_texture = "textures/LapwingBody.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.Material]
albedo_texture = "textures/LapwingBody.png"
alpha_mode = "cutoff:0.35"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapHair]
albedo_texture = "textures/LapwingHair.png"
alpha_mode = "cutoff:0.35"
base_color = [0.78, 0.74, 0.84, 1.0]

[materials.LapClothes]
albedo_texture = "textures/LapwingClothes.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapShoesBag]
albedo_texture = "textures/LapBagShoes.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapwingUnderwear]
albedo_texture = "textures/LapUnder.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.Outline]
base_color = [0.015, 0.014, 0.02, 1.0]

[materials.LapShadow]
alpha_mode = "blend"
base_color = [0.16, 0.12, 0.16, 0.35]
"#
    }
}
