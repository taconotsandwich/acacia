#[test]
fn build_fails_naming_target_when_stage2_compilation_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();

    // Clear Stage 2 compiled outputs so the store lacks a matching compilation.
    let target = ctx.import_target().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    write
        .manifest_mut(&target)
        .set_compiled_outputs(Vec::new(), None)
        .unwrap();
    let cleared = write.commit().unwrap();
    let cleared_generation = cleared.generation_sha256().cloned();
    drop(cleared);

    let err = step_build_shader_library(&ctx)
        .expect_err("missing Stage 2 compilation must fail the build");
    assert!(
        matches!(
            err,
            BuildError::Shaders(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ShaderBuildError::MissingStage2Compilation { target: err_target }
                        if *err_target == target.cache_key()
                )
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        acacia_asset::ProjectImportStore::open(project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        cleared_generation,
        "failed shader step must not write the import store"
    );
}

#[test]
fn build_fails_naming_every_failed_non_editor_only_stage2_output() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    // Import cleanly so we have a real compiled object to attach as last_good
    // (proving acacia build never falls back to last_good).
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let ids = resolve_material_fixture_ids(project_dir);
    let target = ctx.import_target().unwrap();

    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let manifest = store.manifest(&target).unwrap();
    let ready_shader_ref = match &manifest.compiled_output(ids.shader_id).unwrap().state {
        acacia_asset::CompiledOutputState::Ready {
            object_sha256,
            dependencies,
            ..
        } => acacia_asset::CompiledArtifactRef {
            object_sha256: object_sha256.clone(),
            dependencies: dependencies.clone(),
        },
        other => panic!("expected Ready compiled shader, got {other:?}"),
    };
    let mut outputs: Vec<acacia_asset::CompiledOutput> = manifest.compiled_outputs().cloned().collect();
    let library = manifest.shader_library().cloned().unwrap();
    drop(store);

    for compiled in &mut outputs {
        if compiled.asset_id == ids.shader_id {
            compiled.state = acacia_asset::CompiledOutputState::Failed {
                source_path: "assets/shaders/stylized.wgsl".to_owned(),
                message: "unexpected token near tint".to_owned(),
                input_sha256: acacia_asset::hash_bytes(b"failed-shader"),
                last_good: Some(ready_shader_ref.clone()),
            };
        } else if compiled.asset_id == ids.material_shader_id {
            compiled.state = acacia_asset::CompiledOutputState::Failed {
                source_path: "assets/materials/stylized.acaciadata".to_owned(),
                message: "property 'tint' missing from uniform struct".to_owned(),
                input_sha256: acacia_asset::hash_bytes(b"failed-material"),
                last_good: None,
            };
        }
    }
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    write
        .manifest_mut(&target)
        .set_compiled_outputs(outputs, Some(library))
        .unwrap();
    write.commit().unwrap();

    let err = step_build_shader_library(&ctx)
        .expect_err("failed non-editor-only Stage 2 outputs must fail the build");
    let BuildError::Shaders(inner) = err else {
        panic!("expected Shaders error, got: {err:?}");
    };
    let crate::error::ShaderBuildError::CompiledOutputsFailed { failures } = *inner else {
        panic!("expected CompiledOutputsFailed, got: {inner:?}");
    };
    assert!(
        failures.contains(&crate::error::CompiledShaderFailure {
            path: "assets/shaders/stylized.wgsl".to_owned(),
            message: "unexpected token near tint".to_owned(),
            asset_id: ids.shader_id,
        }),
        "missing shader failure in {failures:?}"
    );
    assert!(
        failures.contains(&crate::error::CompiledShaderFailure {
            path: "assets/materials/stylized.acaciadata".to_owned(),
            message: "property 'tint' missing from uniform struct".to_owned(),
            asset_id: ids.material_shader_id,
        }),
        "missing material failure in {failures:?}"
    );
}

#[test]
fn build_excludes_editor_only_shaders_and_materials() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    // Add broken editor-only shader and material assets alongside valid game
    // shaders: client import and build must exclude them from Stage 2,
    // shaders.acsl, and content groups.
    std::fs::create_dir_all(project_dir.join("assets/editor")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/tools/Editor")).unwrap();
    std::fs::write(
        project_dir.join("assets/editor/broken.wgsl"),
        b"fn broken_editor_shader( -> f32 { return 1.0; }\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/tools/Editor/broken_mat.acaciadata"),
        stylized_material_shader_toml("project://assets/editor/broken.wgsl"),
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let ids = resolve_material_fixture_ids(project_dir);
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let editor_shader_id = store
        .registry()
        .lookup_by_path("assets/editor/broken.wgsl")
        .unwrap()
        .id();
    let editor_material_id = store
        .registry()
        .lookup_by_path("assets/tools/Editor/broken_mat.acaciadata")
        .unwrap()
        .id();
    drop(store);

    let output = build_and_pack_content_groups(&ctx).unwrap();
    let library = acacia_shader::ShaderLibrary::decode(
        &std::fs::read(output.library_path.expect("client shader library")).unwrap(),
    )
    .unwrap();
    assert!(
        library
            .package(&acacia_shader::VariantKey::new(
                format!("project://{}", ids.shader_id),
                Default::default(),
            ))
            .is_ok()
    );
    assert!(
        library
            .package(&acacia_shader::VariantKey::new(
                format!("project://{editor_shader_id}"),
                Default::default(),
            ))
            .is_err()
    );

    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap()).unwrap();
    assert!(catalog.resolve_id(ids.shader_id).is_some());
    assert!(catalog.resolve_id(editor_shader_id).is_none());
    assert!(catalog.resolve_id(editor_material_id).is_none());
}

#[test]
fn build_rejects_duplicate_engine_and_project_shader_variant_on_merge() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let target = ctx.import_target().unwrap();

    // Grab a real engine variant key for `acacia-rendering` and insert it into
    // the persisted Stage 2 project library under the same compilation stamp.
    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    crate::package_shaders::register(&mut registry);
    let engine_registries =
        acacia_shader_aot::player_shader_registries(&registry.groups, ctx.engine_packages.enabled());
    let engine_library =
        acacia_shader_aot::build_shader_library(&engine_registries, &[acacia_core::ShaderBackend::Ash]).unwrap();
    let (engine_key, engine_pkg) = engine_library
        .iter()
        .next()
        .expect("acacia-rendering registers at least one engine shader variant");
    let colliding_name = engine_key.shader.clone();

    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let mut project_library =
        acacia_shader::ShaderLibrary::decode(&store.read_shader_library(&target).unwrap().unwrap()).unwrap();
    project_library
        .insert(engine_key.clone(), engine_pkg.clone())
        .unwrap();
    let manifest = store.manifest(&target).unwrap();
    let compiled_outputs: Vec<_> = manifest.compiled_outputs().cloned().collect();
    let mut compiled_library = manifest.shader_library().cloned().unwrap();
    drop(store);

    let encoded = project_library.encode().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let lib_path = savepoint.output_dir().join("shaders.acsl");
    std::fs::write(&lib_path, &encoded).unwrap();
    let prepared = savepoint.prepare(&[lib_path]).unwrap();
    compiled_library.object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
    write.publish_savepoint(prepared).unwrap();
    write
        .manifest_mut(&target)
        .set_compiled_outputs(compiled_outputs, Some(compiled_library))
        .unwrap();
    write.commit().unwrap();

    let err = step_build_shader_library(&ctx)
        .expect_err("duplicate engine and project variant key must fail the build");
    assert!(
        matches!(
            err,
            BuildError::Shaders(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ShaderBuildError::MergeLibrary(
                        acacia_shader::ShaderLibraryError::DuplicateVariant { shader, .. }
                    ) if *shader == colliding_name
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[cfg(feature = "acacia-compute")]
#[test]
fn build_enforces_acacia_compute_when_reusing_stage2_outputs() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_shader_test_manifest(project_dir);
    std::fs::create_dir_all(project_dir.join("assets/shaders")).unwrap();
    std::fs::write(project_dir.join("assets/shaders/compute.wgsl"), CLEAN_WGSL).unwrap();

    let compute_ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&compute_ctx).unwrap();
    let target = compute_ctx.import_target().unwrap();
    let id = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .registry()
        .lookup_by_path("assets/shaders/compute.wgsl")
        .unwrap()
        .id();

    // Disable `acacia-compute` in <name>.acaprj without re-importing: stamp
    // mismatch must fail the build naming the target.
    std::fs::write(
        acacia_project::manifest::find_project_manifest(project_dir).unwrap(),
        "[project]\n[engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .unwrap();
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let stale_err = step_build_shader_library(&ctx)
        .expect_err("stale allow_compute stamp must fail the build");
    assert!(
        matches!(
            stale_err,
            BuildError::Shaders(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ShaderBuildError::MissingStage2Compilation { target: err_target }
                        if *err_target == target.cache_key()
                )
        ),
        "unexpected error: {stale_err:?}"
    );

    // Even if a manifest carries the `allow_compute = false` stamp alongside a
    // Ready compute Shader asset, Stage 2 reuse still rejects it.
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let inputs = acacia_import::collect_project_material_inputs(
        &store,
        &target,
        &[acacia_core::ShaderBackend::Ash],
        false,
    )
    .unwrap();
    let manifest = store.manifest(&target).unwrap();
    let outputs: Vec<_> = manifest.compiled_outputs().cloned().collect();
    let mut library = manifest.shader_library().cloned().unwrap();
    library.compilation_stamp = inputs.compilation_stamp;
    drop(store);

    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    write
        .manifest_mut(&target)
        .set_compiled_outputs(outputs, Some(library))
        .unwrap();
    write.commit().unwrap();

    let err = step_build_shader_library(&ctx)
        .expect_err("Stage 2 reuse must still reject compute shaders without acacia-compute");
    assert!(
        matches!(
            err,
            BuildError::Shaders(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ShaderBuildError::ComputeRequiresPackage { shader, .. }
                        if *shader == format!("project://{id}")
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn server_build_relies_on_stage2_build_only_outputs_without_writing_store() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_material_source_project(project_dir, &["acacia-rendering"]);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Server,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();
    let ids = resolve_material_fixture_ids(project_dir);
    let before_generation = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .cloned();

    let output = build_and_pack_content_groups(&ctx).unwrap();
    assert!(output.library_path.is_none());
    assert_eq!(
        acacia_asset::ProjectImportStore::open(project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        before_generation,
        "server build must rely on Stage 2 BuildOnly outputs and never write the store"
    );

    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap()).unwrap();
    assert!(catalog.resolve_id(ids.include_id).is_none());
    assert!(catalog.resolve_id(ids.shader_id).is_none());
    assert!(catalog.resolve_id(ids.material_shader_id).is_none());
    assert!(catalog.resolve_id(ids.material_instance_id).is_none());
    assert!(catalog.resolve_id(ids.texture_id).is_none());

    // Clearing Stage 2 outputs on a server target fails the build naming the target.
    let target = ctx.import_target().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    write
        .manifest_mut(&target)
        .set_compiled_outputs(Vec::new(), None)
        .unwrap();
    let cleared = write.commit().unwrap();
    let cleared_generation = cleared.generation_sha256().cloned();
    drop(cleared);

    let err = step_build_shader_library(&ctx)
        .expect_err("server target without Stage 2 outputs must fail the build");
    assert!(
        matches!(
            err,
            BuildError::Shaders(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ShaderBuildError::MissingStage2Compilation { target: err_target }
                        if *err_target == target.cache_key()
                )
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        acacia_asset::ProjectImportStore::open(project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        cleared_generation,
        "failed server build check must not mutate the import store"
    );
}
