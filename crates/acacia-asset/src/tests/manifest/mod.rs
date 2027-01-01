use super::*;
use crate::{
    ImportActionIdentity, ImportPrimaryInput, ImportRole, ImporterActionIdentity, ImporterImplementation,
    ImporterSettings, hash_bytes,
};

fn action(source: &str, asset_id: AssetId, target: ImportTarget, dependencies: Vec<AssetId>) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(
            asset_id,
            AssetKey::project(source).unwrap(),
            hash_bytes(format!("source:{source}").as_bytes()),
        )
        .unwrap(),
        Vec::new(),
        dependencies
            .into_iter()
            .map(|asset_id| ImportAssetDependency::new(asset_id, None, Vec::new()).unwrap())
            .collect(),
        ImporterSettings::empty(),
        target,
        ImporterActionIdentity::new(
            "acacia.test",
            "1",
            "default",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap()
}

fn output(asset_id: AssetId, dependencies: Vec<AssetId>) -> ManifestOutput {
    ManifestOutput {
        asset_id,
        subasset: None,
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(asset_id.to_string().as_bytes()),
        dependencies,
        references: Vec::new(),
    }
}

fn record(source: &str, asset_id: AssetId, target: ImportTarget, dependencies: Vec<AssetId>) -> ImportRecord {
    ImportRecord {
        action: action(source, asset_id, target, dependencies.clone()),
        outputs: vec![output(asset_id, dependencies)],
    }
}

#[test]
fn current_schema_round_trips_complete_action_record() {
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let asset_id = AssetId::new();
    let dependency_id = AssetId::new();
    let mut source_record = record("textures/hero.png", asset_id, target.clone(), vec![dependency_id]);
    let fragment = "sprite/idle";
    let subasset_id = AssetId::subasset(asset_id, fragment);
    source_record.outputs.push(ManifestOutput {
        asset_id: subasset_id,
        subasset: Some(fragment.to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"sprite/idle"),
        dependencies: vec![asset_id],
        references: Vec::new(),
    });

    let mut manifest = ImportManifest::new(target);
    manifest.upsert(source_record.clone()).unwrap();
    let serialized = manifest.to_toml().unwrap();
    let reparsed = ImportManifest::from_toml(&serialized).unwrap();
    let parsed = reparsed.get(source_record.action.primary().source_key()).unwrap();

    assert_eq!(parsed.action, source_record.action);
    assert!(
        parsed
            .outputs
            .iter()
            .any(|output| { output.asset_id == subasset_id && output.subasset.as_deref() == Some(fragment) })
    );
    assert_eq!(
        parsed
            .outputs
            .iter()
            .find(|output| output.asset_id == asset_id)
            .unwrap()
            .dependencies,
        vec![dependency_id]
    );
    assert!(serialized.contains("object_sha256 = "));
}

#[test]
fn manifest_output_requires_a_nonnull_digest() {
    let original = output(AssetId::new(), Vec::new());
    let mut encoded = serde_json::to_value(&original).unwrap();
    assert_eq!(
        encoded["object_sha256"],
        serde_json::json!(original.object_sha256.as_str())
    );
    assert_eq!(
        serde_json::from_value::<ManifestOutput>(encoded.clone()).unwrap(),
        original
    );

    encoded["object_sha256"] = serde_json::Value::Null;
    assert_eq!(
        serde_json::from_value::<ManifestOutput>(encoded.clone())
            .unwrap_err()
            .to_string(),
        "invalid type: null, expected a string"
    );

    encoded.as_object_mut().unwrap().remove("object_sha256");
    assert_eq!(
        serde_json::from_value::<ManifestOutput>(encoded)
            .unwrap_err()
            .to_string(),
        "missing field `object_sha256`"
    );
}

#[test]
fn exact_action_equality_controls_manifest_reuse() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let current = action("asset.test", id, target.clone(), Vec::new());
    let mut manifest = ImportManifest::new(target.clone());
    manifest
        .upsert(ImportRecord {
            action: current.clone(),
            outputs: vec![output(id, Vec::new())],
        })
        .unwrap();

    assert!(manifest.matches_action(&current));
    let changed = ImportActionIdentity::new(
        current.primary().clone(),
        current.source_inputs().to_vec(),
        current.asset_dependencies().to_vec(),
        current.settings().clone(),
        target,
        ImporterActionIdentity::new(
            "acacia.test",
            "1",
            "changed",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(!manifest.matches_action(&changed));
}

#[test]
fn managed_importer_rebuild_at_same_version_stays_current() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let make = |version: &str, assembly: &[u8]| {
        ImportActionIdentity::new(
            ImportPrimaryInput::new(id, AssetKey::project("data/table.csv").unwrap(), hash_bytes(b"rows")).unwrap(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            target.clone(),
            ImporterActionIdentity::new(
                "acme.csv",
                version,
                version,
                "acme-editor",
                "test-engine",
                ImporterImplementation::Managed {
                    assembly_sha256: hash_bytes(assembly),
                },
            )
            .unwrap(),
        )
        .unwrap()
    };

    let original = make("1", b"assembly-v1-a");
    let rebuilt_same_version = make("1", b"assembly-v1-b");
    let raised_version = make("2", b"assembly-v2");
    assert_ne!(
        original.sha256(),
        rebuilt_same_version.sha256(),
        "cache key stays exact and includes assembly digest"
    );

    let mut manifest = ImportManifest::new(target);
    manifest
        .upsert(ImportRecord {
            action: original,
            outputs: vec![output(id, Vec::new())],
        })
        .unwrap();

    assert!(
        manifest.matches_action(&rebuilt_same_version),
        "rebuilding managed importer code at the same Version must keep recorded imports current"
    );
    assert!(
        !manifest.matches_action(&raised_version),
        "raising Version must invalidate recorded imports"
    );
}

#[test]
fn manifest_rejects_action_for_another_exact_target() {
    let client = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let server = ImportTarget::standard("linux", ImportRole::Server).unwrap();
    let record = record("asset.test", AssetId::new(), server, Vec::new());

    assert!(ImportManifest::new(client).upsert(record).is_err());
}

#[test]
fn manifest_requires_exactly_one_fragmentless_primary_output() {
    let target = ImportTarget::default();
    let primary_id = AssetId::new();
    let mut missing = record("missing.asset", primary_id, target.clone(), Vec::new());
    missing.outputs.clear();
    assert!(ImportManifest::new(target.clone()).upsert(missing).is_err());

    let mut duplicate = record("duplicate.asset", primary_id, target.clone(), Vec::new());
    duplicate.outputs.push(output(primary_id, Vec::new()));
    assert!(ImportManifest::new(target.clone()).upsert(duplicate).is_err());

    let mut mislabeled = record("mislabeled.asset", primary_id, target.clone(), Vec::new());
    mislabeled.outputs[0].subasset = Some("sprite/idle".to_owned());
    assert!(ImportManifest::new(target).upsert(mislabeled).is_err());
}

#[test]
fn manifest_requires_canonical_subasset_fragment_and_derived_asset_id_pairs() {
    let target = ImportTarget::default();
    let primary_id = AssetId::new();
    let fragment = "sprite/idle";
    let mut valid = record("valid.asset", primary_id, target.clone(), Vec::new());
    valid.outputs.push(ManifestOutput {
        asset_id: AssetId::subasset(primary_id, fragment),
        subasset: Some(fragment.to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"valid subasset"),
        dependencies: Vec::new(),
        references: Vec::new(),
    });
    ImportManifest::new(target.clone()).upsert(valid).unwrap();

    let mut missing_fragment = record("missing-fragment.asset", primary_id, target.clone(), Vec::new());
    missing_fragment.outputs.push(output(AssetId::new(), Vec::new()));
    assert!(ImportManifest::new(target.clone()).upsert(missing_fragment).is_err());

    let mut mismatched_id = record("mismatched-id.asset", primary_id, target.clone(), Vec::new());
    let mut mismatched_output = output(AssetId::new(), Vec::new());
    mismatched_output.subasset = Some(fragment.to_owned());
    mismatched_id.outputs.push(mismatched_output);
    assert!(ImportManifest::new(target.clone()).upsert(mismatched_id).is_err());

    let mut noncanonical = record("noncanonical.asset", primary_id, target.clone(), Vec::new());
    noncanonical.outputs.push(ManifestOutput {
        asset_id: AssetId::subasset(primary_id, fragment),
        subasset: Some("sprite//idle".to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"noncanonical subasset"),
        dependencies: Vec::new(),
        references: Vec::new(),
    });
    assert!(ImportManifest::new(target).upsert(noncanonical).is_err());
}

#[test]
fn output_and_reverse_dependency_queries_are_manifest_scoped() {
    let target = ImportTarget::default();
    let dependency = AssetId::new();
    let dependent = AssetId::new();
    let source_key = AssetKey::project("dependent.asset").unwrap();
    let mut manifest = ImportManifest::new(target.clone());
    manifest
        .upsert(record("dependent.asset", dependent, target, vec![dependency]))
        .unwrap();

    assert_eq!(manifest.dependencies_of(dependent), vec![dependency]);
    assert_eq!(manifest.dependents_of(dependency), vec![dependent]);
    assert_eq!(manifest.dependent_sources_of(dependency), vec![source_key]);
}

#[test]
fn reverse_dependency_queries_include_action_only_references() {
    let target = ImportTarget::default();
    let streamed_tile = AssetId::new();
    let terrain = AssetId::new();
    let source_key = AssetKey::project("terrain.acaciadata").unwrap();
    let mut rec = record("terrain.acaciadata", terrain, target.clone(), vec![streamed_tile]);
    // Lazy references stay in action.asset_dependencies without entering output.dependencies.
    rec.outputs[0].dependencies.clear();
    let mut manifest = ImportManifest::new(target);
    manifest.upsert(rec).unwrap();

    assert!(manifest.dependencies_of(terrain).is_empty());
    assert_eq!(manifest.dependents_of(streamed_tile), vec![terrain]);
    assert_eq!(manifest.dependent_sources_of(streamed_tile), vec![source_key]);
}

/// A data asset names a texture in a field: a reference, not a dependency.
/// The editor's reverse queries find the data asset, before and after the
/// manifest is written and read back.
#[test]
fn reverse_dependency_queries_find_a_data_asset_by_the_texture_it_references() {
    let target = ImportTarget::default();
    let texture = AssetId::new();
    let quest = AssetId::new();
    let source_key = AssetKey::project("quest.acaciadata").unwrap();
    let mut quest_record = record("quest.acaciadata", quest, target.clone(), Vec::new());
    quest_record.outputs[0] = toml::from_str(&format!(
        "asset_id = \"{quest}\"\ntype_name = \"QuestData\"\nobject_sha256 = \"{}\"\nreferences = [\"{texture}\"]\n",
        hash_bytes(b"quest").as_str()
    ))
    .expect("a manifest output records the assets it references");
    let mut manifest = ImportManifest::new(target);
    manifest.upsert(quest_record).unwrap();
    let reparsed = ImportManifest::from_toml(&manifest.to_toml().unwrap()).unwrap();

    for manifest in [&manifest, &reparsed] {
        assert!(manifest.dependencies_of(quest).is_empty());
        assert_eq!(manifest.dependents_of(texture), vec![quest]);
        assert_eq!(manifest.dependent_sources_of(texture), vec![source_key.clone()]);
    }
}

#[test]
fn duplicate_output_ownership_is_rejected_but_objects_may_be_shared() {
    let target = ImportTarget::default();
    let shared_id = AssetId::new();
    let first = record("first.asset", shared_id, target.clone(), Vec::new());
    let mut duplicate = record("second.asset", shared_id, target.clone(), Vec::new());
    duplicate.outputs[0].object_sha256 = first.outputs[0].object_sha256.clone();
    let mut manifest = ImportManifest::new(target.clone());
    manifest.insert_new(first).unwrap();
    assert!(matches!(
        manifest.insert_new(duplicate),
        Err(AssetRegistryError::Duplicate(_))
    ));

    let mut shared_object = record("third.asset", AssetId::new(), target, Vec::new());
    shared_object.outputs[0].object_sha256 = manifest.all_records().next().unwrap().outputs[0].object_sha256.clone();
    manifest.upsert(shared_object).unwrap();
}

#[test]
fn a_moved_source_supersedes_its_record_at_the_old_path() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let mut manifest = ImportManifest::new(target.clone());
    let before = record("before.asset", id, target.clone(), Vec::new());
    manifest.upsert(before.clone()).unwrap();

    let after = record("after.asset", id, target, Vec::new());
    let previous = manifest.upsert(after.clone()).unwrap();

    assert_eq!(previous, Some(before));
    let kept: Vec<_> = manifest.all_records().collect();
    assert_eq!(kept, vec![&after]);
    assert_eq!(manifest.output(id).map(|output| output.asset_id), Some(id));
}

#[test]
fn output_dependencies_must_be_declared_by_the_action_or_emitted_locally() {
    let target = ImportTarget::default();
    let source = AssetId::new();
    let undeclared = AssetId::new();
    let invalid = ImportRecord {
        action: action("invalid.asset", source, target.clone(), Vec::new()),
        outputs: vec![output(source, vec![undeclared])],
    };
    assert!(ImportManifest::new(target).upsert(invalid).is_err());
}

#[test]
fn output_cannot_depend_on_itself() {
    let target = ImportTarget::default();
    let source = AssetId::new();
    let mut invalid = record("invalid.asset", source, target.clone(), Vec::new());
    invalid.outputs[0].dependencies = vec![source];

    assert!(ImportManifest::new(target).upsert(invalid).is_err());
}

#[test]
fn duplicate_outputs_inside_one_record_are_rejected() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let mut duplicate = record("asset.test", id, target.clone(), Vec::new());
    duplicate.outputs.push(output(id, Vec::new()));
    assert!(matches!(
        ImportManifest::new(target).upsert(duplicate),
        Err(AssetRegistryError::Duplicate(_))
    ));
}

#[test]
fn remove_source_uses_the_exact_primary_asset_key() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let source_key = AssetKey::project("asset.test").unwrap();
    let mut manifest = ImportManifest::new(target.clone());
    manifest.upsert(record("asset.test", id, target, Vec::new())).unwrap();

    let removed = manifest.remove_source(&source_key).unwrap();
    assert_eq!(removed.outputs[0].asset_id, id);
    assert!(manifest.is_empty());
}

#[test]
fn serialization_is_deterministic_by_primary_asset_key() {
    let target = ImportTarget::default();
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let first_record = record("a.asset", first_id, target.clone(), Vec::new());
    let second_record = record("b.asset", second_id, target.clone(), Vec::new());
    let mut first = ImportManifest::new(target.clone());
    first.upsert(second_record.clone()).unwrap();
    first.upsert(first_record.clone()).unwrap();
    let mut second = ImportManifest::new(target);
    second.upsert(first_record).unwrap();
    second.upsert(second_record).unwrap();

    assert_eq!(first.to_toml().unwrap(), second.to_toml().unwrap());
}

#[test]
fn malformed_current_manifest_and_unknown_schema_are_rejected() {
    let serialized = ImportManifest::new(ImportTarget::default()).to_toml().unwrap();
    let with_unknown = serialized.replace(
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}"),
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}\nunknown = true"),
    );
    assert!(matches!(
        ImportManifest::from_toml(&with_unknown),
        Err(AssetRegistryError::Toml(_))
    ));
    const UNSUPPORTED: u32 = IMPORT_MANIFEST_SCHEMA + 1;
    let whole = serialized.replace(
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}"),
        &format!("schema = {UNSUPPORTED}"),
    );
    assert!(matches!(
        ImportManifest::from_toml(&whole),
        Err(AssetRegistryError::UnsupportedSchema {
            version: UNSUPPORTED,
            ..
        })
    ));
    let error = ImportManifest::from_toml(&format!("schema = {UNSUPPORTED}"))
        .expect_err("only the current import manifest schema is supported");
    assert!(matches!(
        error,
        AssetRegistryError::UnsupportedSchema {
            version: UNSUPPORTED,
            expected: IMPORT_MANIFEST_SCHEMA,
            ..
        }
    ));
    assert_eq!(
        error.to_string(),
        format!("import manifest: unsupported version {UNSUPPORTED}; expected {IMPORT_MANIFEST_SCHEMA}")
    );
}

#[test]
fn compiled_outputs_and_shader_library_round_trip_canonical_toml() {
    let target = ImportTarget::standard("macos", ImportRole::Editor).unwrap();
    let raw_id = AssetId::new();
    let ready_id = AssetId::new();
    let build_only_id = AssetId::new();
    let failed_no_good_id = AssetId::new();
    let failed_with_good_id = AssetId::new();

    let mut manifest = ImportManifest::new(target.clone());
    for (path, id) in [
        ("assets/raw.bin", raw_id),
        ("assets/ready.wgsl", ready_id),
        ("assets/include.wgsl", build_only_id),
        ("assets/broken.wgsl", failed_no_good_id),
        ("assets/regressed.acaciadata", failed_with_good_id),
    ] {
        manifest.upsert(record(path, id, target.clone(), Vec::new())).unwrap();
    }

    // Empty compiled state is omitted from canonical TOML.
    let without_compiled = manifest.to_toml().unwrap();
    assert!(!without_compiled.contains("compiled_outputs"));
    assert!(!without_compiled.contains("shader_library"));
    assert_eq!(
        ImportManifest::from_toml(&without_compiled).unwrap().to_toml().unwrap(),
        without_compiled
    );

    let ready_compiled = CompiledOutput {
        asset_id: ready_id,
        type_name: "acacia.shader.shader".to_owned(),
        state: CompiledOutputState::Ready {
            object_sha256: hash_bytes(b"compiled ready"),
            dependencies: vec![raw_id, raw_id],
            input_sha256: hash_bytes(b"ready input"),
        },
    };
    let build_only_compiled = CompiledOutput {
        asset_id: build_only_id,
        type_name: "acacia.shader.shader".to_owned(),
        state: CompiledOutputState::BuildOnly {
            input_sha256: hash_bytes(b"include input"),
        },
    };
    let failed_no_good_compiled = CompiledOutput {
        asset_id: failed_no_good_id,
        type_name: "acacia.shader.shader".to_owned(),
        state: CompiledOutputState::Failed {
            source_path: "assets/broken.wgsl".to_owned(),
            message: "assets/broken.wgsl:3:1\nexpected `;`".to_owned(),
            input_sha256: hash_bytes(b"broken input"),
            last_good: None,
        },
    };
    let failed_with_good_compiled = CompiledOutput {
        asset_id: failed_with_good_id,
        type_name: "acacia.render.material_shader".to_owned(),
        state: CompiledOutputState::Failed {
            source_path: "assets/regressed.acaciadata".to_owned(),
            message: "unknown uniform `tint`".to_owned(),
            input_sha256: hash_bytes(b"regressed input"),
            last_good: Some(CompiledArtifactRef {
                object_sha256: hash_bytes(b"last good material"),
                dependencies: vec![ready_id, raw_id, ready_id],
            }),
        },
    };
    let shader_library = CompiledShaderLibrary {
        object_sha256: hash_bytes(b"project shader library"),
        backends: vec!["wgpu".to_owned(), "metal".to_owned(), "wgpu".to_owned()],
        compilation_stamp: hash_bytes(b"stamp-v1"),
    };

    let mut reversed = manifest.clone();
    manifest
        .set_compiled_outputs(
            vec![
                ready_compiled.clone(),
                build_only_compiled.clone(),
                failed_no_good_compiled.clone(),
                failed_with_good_compiled.clone(),
            ],
            Some(shader_library.clone()),
        )
        .unwrap();
    reversed
        .set_compiled_outputs(
            vec![
                failed_with_good_compiled,
                failed_no_good_compiled,
                build_only_compiled,
                ready_compiled,
            ],
            Some(CompiledShaderLibrary {
                backends: vec!["metal".to_owned(), "wgpu".to_owned()],
                ..shader_library
            }),
        )
        .unwrap();

    let serialized = manifest.to_toml().unwrap();
    assert_eq!(serialized, reversed.to_toml().unwrap());
    let reparsed = ImportManifest::from_toml(&serialized).unwrap();
    assert_eq!(reparsed.to_toml().unwrap(), serialized);

    assert_eq!(reparsed.compiled_outputs().count(), 4);
    assert!(reparsed.compiled_output(raw_id).is_none());
    assert!(matches!(
        reparsed.compiled_output(ready_id).map(|entry| &entry.state),
        Some(CompiledOutputState::Ready { dependencies, .. }) if dependencies == &vec![raw_id]
    ));
    assert!(reparsed.is_build_only(build_only_id));
    assert!(!reparsed.is_build_only(raw_id));
    assert!(!reparsed.is_build_only(ready_id));
    assert!(!reparsed.is_build_only(failed_no_good_id));
    assert!(!reparsed.is_build_only(failed_with_good_id));
    assert!(!reparsed.is_build_only(AssetId::new()));
    assert_eq!(
        reparsed.shader_library().map(|lib| lib.backends.as_slice()),
        Some(["metal".to_owned(), "wgpu".to_owned()].as_slice())
    );
    match reparsed.compiled_output(failed_no_good_id).map(|entry| &entry.state) {
        Some(CompiledOutputState::Failed { message, last_good, .. }) => {
            assert_eq!(message, "assets/broken.wgsl:3:1\nexpected `;`");
            assert!(last_good.is_none());
        }
        other => panic!("unexpected failed_no_good state: {other:?}"),
    }
    let mut expected_good_deps = vec![ready_id, raw_id];
    expected_good_deps.sort_by_key(AssetId::value);
    match reparsed.compiled_output(failed_with_good_id).map(|entry| &entry.state) {
        Some(CompiledOutputState::Failed {
            last_good: Some(last_good),
            ..
        }) => {
            assert_eq!(last_good.object_sha256, hash_bytes(b"last good material"));
            assert_eq!(last_good.dependencies, expected_good_deps);
        }
        other => panic!("unexpected failed_with_good state: {other:?}"),
    }
}

#[test]
fn published_outputs_follow_the_publishing_rule() {
    let target = ImportTarget::editor();
    let raw_id = AssetId::new();
    let ready_id = AssetId::new();
    let build_only_id = AssetId::new();
    let failed_no_good_id = AssetId::new();
    let failed_with_good_id = AssetId::new();
    let dep_id = AssetId::new();

    let mut manifest = ImportManifest::new(target.clone());
    for (path, id) in [
        ("assets/raw.bin", raw_id),
        ("assets/ready.wgsl", ready_id),
        ("assets/include.wgsl", build_only_id),
        ("assets/broken.wgsl", failed_no_good_id),
        ("assets/regressed.acaciadata", failed_with_good_id),
    ] {
        manifest.upsert(record(path, id, target.clone(), Vec::new())).unwrap();
    }

    let raw_stage1 = manifest.output(raw_id).unwrap().clone();
    let ready_stage1 = manifest.output(ready_id).unwrap().clone();
    let ready_compiled_sha = hash_bytes(b"ready compiled");
    let last_good_sha = hash_bytes(b"last good compiled");

    manifest
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: ready_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: ready_compiled_sha.clone(),
                        dependencies: vec![dep_id],
                        input_sha256: hash_bytes(b"ready in"),
                    },
                },
                CompiledOutput {
                    asset_id: build_only_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::BuildOnly {
                        input_sha256: hash_bytes(b"include in"),
                    },
                },
                CompiledOutput {
                    asset_id: failed_no_good_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/broken.wgsl".to_owned(),
                        message: "syntax error".to_owned(),
                        input_sha256: hash_bytes(b"broken in"),
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: failed_with_good_id,
                    type_name: "acacia.render.material_instance".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/regressed.acaciadata".to_owned(),
                        message: "bad property".to_owned(),
                        input_sha256: hash_bytes(b"regressed in"),
                        last_good: Some(CompiledArtifactRef {
                            object_sha256: last_good_sha.clone(),
                            dependencies: vec![ready_id],
                        }),
                    },
                },
            ],
            None,
        )
        .unwrap();

    assert_eq!(manifest.output(ready_id), Some(&ready_stage1));
    assert_eq!(manifest.published_output(raw_id), Some(raw_stage1.clone()));
    assert_eq!(
        manifest.published_output(ready_id),
        Some(ManifestOutput {
            asset_id: ready_id,
            subasset: None,
            type_name: "acacia.shader.shader".to_owned(),
            object_sha256: ready_compiled_sha,
            dependencies: vec![dep_id],
            references: Vec::new(),
        })
    );
    assert_eq!(manifest.published_output(build_only_id), None);
    assert_eq!(manifest.published_output(failed_no_good_id), None);
    assert_eq!(
        manifest.published_output(failed_with_good_id),
        Some(ManifestOutput {
            asset_id: failed_with_good_id,
            subasset: None,
            type_name: "acacia.render.material_instance".to_owned(),
            object_sha256: last_good_sha,
            dependencies: vec![ready_id],
            references: Vec::new(),
        })
    );
    assert_eq!(manifest.published_output(AssetId::new()), None);

    let published = manifest.published_outputs();
    assert_eq!(published.len(), 3);
    assert_eq!(published, {
        let mut expected = vec![
            raw_stage1,
            manifest.published_output(ready_id).unwrap(),
            manifest.published_output(failed_with_good_id).unwrap(),
        ];
        expected.sort_by_key(|output| output.asset_id.value());
        expected
    });
}

#[test]
fn set_compiled_outputs_rejects_unknown_assets_duplicates_and_invalid_fields() {
    let target = ImportTarget::editor();
    let known = AssetId::new();
    let unknown = AssetId::new();
    let mut manifest = ImportManifest::new(target.clone());
    manifest
        .upsert(record("assets/known.wgsl", known, target, Vec::new()))
        .unwrap();

    let initial_compiled = CompiledOutput {
        asset_id: known,
        type_name: "acacia.shader.shader".to_owned(),
        state: CompiledOutputState::BuildOnly {
            input_sha256: hash_bytes(b"initial"),
        },
    };
    let initial_library = CompiledShaderLibrary {
        object_sha256: hash_bytes(b"lib"),
        backends: vec!["wgpu".to_owned()],
        compilation_stamp: hash_bytes(b"stamp"),
    };
    manifest
        .set_compiled_outputs(vec![initial_compiled.clone()], Some(initial_library.clone()))
        .unwrap();

    let unknown_err = manifest
        .set_compiled_outputs(
            vec![CompiledOutput {
                asset_id: unknown,
                type_name: "acacia.shader.shader".to_owned(),
                state: CompiledOutputState::BuildOnly {
                    input_sha256: hash_bytes(b"unknown"),
                },
            }],
            None,
        )
        .unwrap_err();
    assert!(matches!(unknown_err, AssetRegistryError::Import(_)));
    assert_eq!(manifest.compiled_output(known), Some(&initial_compiled));
    assert_eq!(manifest.shader_library(), Some(&initial_library));

    let duplicate_err = manifest
        .set_compiled_outputs(
            vec![
                initial_compiled.clone(),
                CompiledOutput {
                    asset_id: known,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: hash_bytes(b"dup"),
                        dependencies: Vec::new(),
                        input_sha256: hash_bytes(b"dup in"),
                    },
                },
            ],
            None,
        )
        .unwrap_err();
    assert!(matches!(duplicate_err, AssetRegistryError::Duplicate(_)));
    assert_eq!(manifest.compiled_output(known), Some(&initial_compiled));

    assert!(
        manifest
            .set_compiled_outputs(
                vec![CompiledOutput {
                    asset_id: known,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: hash_bytes(b"self dep"),
                        dependencies: vec![known],
                        input_sha256: hash_bytes(b"in"),
                    },
                }],
                None,
            )
            .is_err()
    );
    assert!(
        manifest
            .set_compiled_outputs(
                vec![CompiledOutput {
                    asset_id: known,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/known.wgsl".to_owned(),
                        message: "error".to_owned(),
                        input_sha256: hash_bytes(b"in"),
                        last_good: Some(CompiledArtifactRef {
                            object_sha256: hash_bytes(b"self dep"),
                            dependencies: vec![known],
                        }),
                    },
                }],
                None,
            )
            .is_err()
    );
    assert!(
        manifest
            .set_compiled_outputs(
                vec![CompiledOutput {
                    asset_id: known,
                    type_name: " ".to_owned(),
                    state: CompiledOutputState::BuildOnly {
                        input_sha256: hash_bytes(b"in"),
                    },
                }],
                None,
            )
            .is_err()
    );
    assert!(
        manifest
            .set_compiled_outputs(
                vec![CompiledOutput {
                    asset_id: known,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: String::new(),
                        message: "error".to_owned(),
                        input_sha256: hash_bytes(b"in"),
                        last_good: None,
                    },
                }],
                None,
            )
            .is_err()
    );
    assert!(
        manifest
            .set_compiled_outputs(
                vec![CompiledOutput {
                    asset_id: known,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/known.wgsl".to_owned(),
                        message: " \n\t ".to_owned(),
                        input_sha256: hash_bytes(b"in"),
                        last_good: None,
                    },
                }],
                None,
            )
            .is_err()
    );
    assert!(
        manifest
            .set_compiled_outputs(
                Vec::new(),
                Some(CompiledShaderLibrary {
                    object_sha256: hash_bytes(b"lib"),
                    backends: vec![String::new()],
                    compilation_stamp: hash_bytes(b"stamp"),
                }),
            )
            .is_err()
    );
}

#[test]
fn removing_or_replacing_a_source_prunes_orphaned_compiled_outputs() {
    let target = ImportTarget::editor();
    let primary_id = AssetId::new();
    let fragment = "variant/0";
    let subasset_id = AssetId::subasset(primary_id, fragment);

    let mut with_subasset = record("assets/shader.wgsl", primary_id, target.clone(), Vec::new());
    with_subasset.outputs.push(ManifestOutput {
        asset_id: subasset_id,
        subasset: Some(fragment.to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"subasset"),
        dependencies: Vec::new(),
        references: Vec::new(),
    });

    let mut manifest = ImportManifest::new(target.clone());
    manifest.upsert(with_subasset).unwrap();
    manifest
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: primary_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: hash_bytes(b"primary compiled"),
                        dependencies: Vec::new(),
                        input_sha256: hash_bytes(b"primary in"),
                    },
                },
                CompiledOutput {
                    asset_id: subasset_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::BuildOnly {
                        input_sha256: hash_bytes(b"sub in"),
                    },
                },
            ],
            None,
        )
        .unwrap();

    manifest
        .upsert(record("assets/shader.wgsl", primary_id, target.clone(), Vec::new()))
        .unwrap();
    assert!(manifest.compiled_output(primary_id).is_some());
    assert!(manifest.compiled_output(subasset_id).is_none());
    let round_tripped = ImportManifest::from_toml(&manifest.to_toml().unwrap()).unwrap();
    assert!(round_tripped.compiled_output(primary_id).is_some());

    // Moving a source to a new path also prunes dropped subassets' compiled outputs.
    let mut moved_with_sub = record("assets/shader.wgsl", primary_id, target.clone(), Vec::new());
    moved_with_sub.outputs.push(ManifestOutput {
        asset_id: subasset_id,
        subasset: Some(fragment.to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"subasset"),
        dependencies: Vec::new(),
        references: Vec::new(),
    });
    manifest.upsert(moved_with_sub).unwrap();
    manifest
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: primary_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: hash_bytes(b"primary compiled"),
                        dependencies: Vec::new(),
                        input_sha256: hash_bytes(b"primary in"),
                    },
                },
                CompiledOutput {
                    asset_id: subasset_id,
                    type_name: "acacia.shader.shader".to_owned(),
                    state: CompiledOutputState::BuildOnly {
                        input_sha256: hash_bytes(b"sub in"),
                    },
                },
            ],
            None,
        )
        .unwrap();
    manifest
        .upsert(record("assets/moved.wgsl", primary_id, target, Vec::new()))
        .unwrap();
    assert!(manifest.compiled_output(primary_id).is_some());
    assert!(manifest.compiled_output(subasset_id).is_none());

    let moved_key = AssetKey::project("assets/moved.wgsl").unwrap();
    manifest.remove_source(&moved_key).unwrap();
    assert!(manifest.compiled_output(primary_id).is_none());
    assert_eq!(manifest.compiled_outputs().count(), 0);
    let round_tripped = ImportManifest::from_toml(&manifest.to_toml().unwrap()).unwrap();
    assert_eq!(round_tripped.compiled_outputs().count(), 0);
}
