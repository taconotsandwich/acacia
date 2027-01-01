const EMPTY_COMPUTE: &str = sources::EMPTY;

fn empty_package(name: &str, workgroup_size: [u32; 3]) -> ComputeShaderPackage {
    baked_compute_package(
        &format!(
            "@compute @workgroup_size({}, {}, {})\nfn {name}() {{}}\n",
            workgroup_size[0], workgroup_size[1], workgroup_size[2]
        ),
        vec![kernel(name, workgroup_size, &[])],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    )
}

#[test]
fn load_package_creates_gpu_shader_module() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry
        .load_package(empty_package("main", [1, 1, 1]), &gpu, &mut modules)
        .expect("baked compute shader module should load");

    let module = registry.get(handle).unwrap().module.expect("module handle");
    assert!(modules.get(module).is_ok());
    assert!(registry.kernel(handle, "main").is_ok());
}

#[test]
fn load_package_rejects_corrupted_backend_artifact() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut registry = ComputeShaderRegistry::new();
    let mut package = empty_package("main", [1, 1, 1]);
    let mut artifact = package.shader().artifact(gpu.backend().id).unwrap().clone();
    artifact.artifact.payload = b"this is not a shader artifact".as_slice().into();
    artifact.artifact_digest = [255; 32];
    package.shader = ShaderArtifactPackage::new(
        vec![artifact],
        package.shader().entries().to_vec(),
        Vec::new(),
    )
    .unwrap();

    assert!(matches!(
        registry.load_package(package, &gpu, &mut modules),
        Err(GpuError::Rhi(_))
    ));
}

#[test]
fn destroy_with_modules_removes_gpu_shader_module() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry
        .load_package(empty_package("main", [1, 1, 1]), &gpu, &mut modules)
        .unwrap();
    let module = registry.get(handle).unwrap().module.unwrap();

    assert!(registry.destroy_with_modules(handle, &mut modules, None));
    assert!(modules.get(module).is_err());
}

#[test]
fn multiple_baked_kernels_preserve_names_and_workgroup_sizes() {
    let source = sources::WORKGROUPS;
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(baked_compute_package(
        source,
        vec![
            kernel("scale", [64, 1, 1], &[]),
            kernel("offset", [32, 2, 1], &[]),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    ));

    for (name, workgroup_size) in [("scale", [64, 1, 1]), ("offset", [32, 2, 1])] {
        let kernel = registry.kernel(handle, name).unwrap();
        let loaded = registry.kernel_entry(handle, kernel).unwrap();
        assert_eq!(loaded.name, name);
        assert_eq!(loaded.workgroup_size, workgroup_size);
    }
    assert!(registry.get(handle).unwrap().module.is_none());
}

fn uniform_package(fields: Vec<ComputeUniformField>) -> ComputeShaderPackage {
    baked_compute_package(
        EMPTY_COMPUTE,
        vec![kernel("main", [1, 1, 1], &[0])],
        fields,
        Vec::new(),
        vec![ComputeUniformLayout {
            name: "parameters".to_string(),
            binding: 0,
        }],
        Vec::new(),
        16,
    )
}

#[test]
fn scalar_and_vector_uniform_mutation_uses_baked_offsets() {
    let fields = [
        ComputeUniformField {
            name: "multiplier".to_string(),
            offset: 0,
            size: 4,
        },
        ComputeUniformField {
            name: "count".to_string(),
            offset: 4,
            size: 4,
        },
        ComputeUniformField {
            name: "color".to_string(),
            offset: 0,
            size: 16,
        },
    ];
    let mut registry = ComputeShaderRegistry::new();

    let scalar = registry.register_package(uniform_package(fields[..2].to_vec()));
    assert_eq!(registry.set_float(scalar, registry.input(scalar, "multiplier").unwrap(), 2.5), Ok(()));
    assert_eq!(registry.set_int(scalar, registry.input(scalar, "count").unwrap(), 42), Ok(()));
    let entry = registry.get(scalar).unwrap();
    assert_eq!(
        f32::from_le_bytes(entry.uniform_data[..4].try_into().unwrap()),
        2.5
    );
    assert_eq!(
        i32::from_le_bytes(entry.uniform_data[4..8].try_into().unwrap()),
        42
    );

    let vector = registry.register_package(uniform_package(vec![fields[2].clone()]));
    assert_eq!(registry.set_vector(vector, registry.input(vector, "color").unwrap(), [1.0, 0.5, 0.25, 1.0]), Ok(()));
    let data = &registry.get(vector).unwrap().uniform_data;
    assert_eq!(f32::from_le_bytes(data[..4].try_into().unwrap()), 1.0);
    assert_eq!(f32::from_le_bytes(data[12..16].try_into().unwrap()), 1.0);
    assert_eq!(
        registry.input(vector, "missing"),
        Err(ComputeInputError::InputNotFound {
            name: "missing".to_string()
        })
    );
}

#[test]
fn parameter_setters_reject_non_finite_values_short_fields_and_stale_handles() {
    let fields = vec![ComputeUniformField {
        name: "scalar".to_string(),
        offset: 0,
        size: 4,
    }];
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(uniform_package(fields));
    let scalar = registry.input(handle, "scalar").unwrap();
    let before = registry.get(handle).unwrap().uniform_data.clone();

    assert_eq!(
        registry.set_float(handle, scalar, f32::NAN),
        Err(ComputeInputError::NonFiniteValue {
            name: "scalar".to_string()
        })
    );
    assert_eq!(
        registry.set_vector(handle, scalar, [0.0, f32::INFINITY, 0.0, 0.0]),
        Err(ComputeInputError::NonFiniteValue {
            name: "scalar".to_string()
        })
    );
    let too_small = Err(ComputeInputError::InputTypeMismatch {
        name: "scalar".to_string(),
        expected: "a vec4 in the uniform block",
    });
    assert_eq!(registry.set_vector(handle, scalar, [1.0; 4]), too_small);
    assert_eq!(registry.get(handle).unwrap().uniform_data, before);

    assert!(registry.destroy(handle));
    assert_eq!(
        registry.set_int(handle, scalar, 1),
        Err(ComputeInputError::InvalidShaderHandle)
    );
}

#[test]
fn check_kernel_accepts_only_a_live_shader_and_its_own_kernel() {
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(empty_package("main", [1, 1, 1]));
    let other = registry.register_package(empty_package("main", [1, 1, 1]));
    let kernel = registry.kernel(handle, "main").unwrap();

    assert!(registry.check_kernel(handle, kernel).is_ok());
    assert!(matches!(
        registry.check_kernel(other, kernel),
        Err(ComputeQueueError::ForeignKernel)
    ));
    assert!(registry.destroy(handle));
    assert!(matches!(
        registry.check_kernel(handle, kernel),
        Err(ComputeQueueError::InvalidShaderHandle)
    ));
    assert!(matches!(
        registry.kernel(handle, "main"),
        Err(ComputeQueueError::InvalidShaderHandle)
    ));
}

#[test]
fn check_kernel_refuses_unbound_active_bindings_of_every_kind() {
    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [1; 32],
            interface_digest: [1; 32],
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: std::sync::Arc::from([]),
                backend_abi: std::sync::Arc::from([]),
            },
        }],
        vec![
            crate::api::ShaderEntryPoint {
                stage: ShaderStage::Compute,
                name: "needs_all".to_string(),
                id: ShaderEntryPointId::new(1, 1).unwrap(),
            },
            crate::api::ShaderEntryPoint {
                stage: ShaderStage::Compute,
                name: "needs_none".to_string(),
                id: ShaderEntryPointId::new(1, 2).unwrap(),
            },
        ],
        Vec::new(),
    )
    .unwrap();
    let metadata = ComputeShaderMetadata::new(
        vec![kernel("needs_all", [1, 1, 1], &[0, 1, 2]), kernel("needs_none", [1, 1, 1], &[])],
        Vec::new(),
        vec![ComputeStorageBufferLayout {
            name: "values".to_string(),
            binding: 0,
            read_only: false,
        }],
        Vec::new(),
        vec![ComputeTextureLayout {
            name: "source".to_string(),
            binding: 1,
            sample_type: TextureSampleClass::Float,
        }],
        vec![ComputeStorageTextureLayout {
            name: "target".to_string(),
            binding: 2,
            format: crate::TextureFormat::Rgba16Float,
        }],
        0,
    )
    .unwrap();
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(ComputeShaderPackage::new(shader, metadata).unwrap());

    let needs_all = registry.kernel(handle, "needs_all").unwrap();
    let needs_none = registry.kernel(handle, "needs_none").unwrap();
    assert!(registry.check_kernel(handle, needs_none).is_ok());
    assert!(matches!(
        registry.check_kernel(handle, needs_all),
        Err(ComputeQueueError::InputNotSet { name }) if name == "values"
    ));

    let values = registry.input(handle, "values").unwrap();
    assert_eq!(
        registry.set_buffer_binding(handle, values, None),
        Err(ComputeInputError::InvalidBuffer {
            name: "values".to_string()
        })
    );
    let buffer = Handle::from_parts(0, 1).unwrap();
    assert_eq!(registry.set_buffer_binding(handle, values, Some(buffer)), Ok(()));
    assert!(matches!(
        registry.check_kernel(handle, needs_all),
        Err(ComputeQueueError::InputNotSet { name }) if name == "source"
    ));

    let source_tex =
        acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeTexture(1));
    assert_eq!(registry.set_texture_binding(handle, registry.input(handle, "source").unwrap(), source_tex), Ok(()));
    assert!(matches!(
        registry.check_kernel(handle, needs_all),
        Err(ComputeQueueError::InputNotSet { name }) if name == "target"
    ));

    let target_tex = Handle::from_parts(0, 1).unwrap();
    assert_eq!(
        registry.set_storage_texture_binding(
            handle,
            registry.input(handle, "target").unwrap(),
            Some((target_tex, crate::TextureFormat::Rgba16Float, 1))
        ),
        Ok(())
    );
    assert!(registry.check_kernel(handle, needs_all).is_ok());
}

#[test]
fn texture_and_storage_setters_enforce_rule_two_and_preserve_previous_bindings() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [2; 32],
            artifact_digest: [2; 32],
            interface_digest: [2; 32],
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: std::sync::Arc::from([]),
                backend_abi: std::sync::Arc::from([]),
            },
        }],
        vec![crate::api::ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: "main".to_string(),
            id: ShaderEntryPointId::new(1, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap();
    let metadata = ComputeShaderMetadata::new(
        vec![kernel("main", [1, 1, 1], &[0, 1])],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        vec![ComputeTextureLayout {
            name: "source".to_string(),
            binding: 0,
            sample_type: TextureSampleClass::Float,
        }],
        vec![ComputeStorageTextureLayout {
            name: "target".to_string(),
            binding: 1,
            format: crate::TextureFormat::Rgba16Float,
        }],
        0,
    )
    .unwrap();
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(ComputeShaderPackage::new(shader, metadata).unwrap());

    let tex_a = texture_ref_from_parts(TextureRefParts::RuntimeTexture(11));
    let rt_a = Handle::from_parts(1, 1).unwrap();
    let source = registry.input(handle, "source").unwrap();
    let target = registry.input(handle, "target").unwrap();
    assert_eq!(
        registry.set_buffer_binding(handle, source, Some(Handle::from_parts(0, 1).unwrap())),
        Err(ComputeInputError::InputTypeMismatch {
            name: "source".to_string(),
            expected: "a storage buffer",
        })
    );
    assert_eq!(registry.set_texture_binding(handle, source, tex_a), Ok(()));
    assert_eq!(
        registry.set_storage_texture_binding(handle, target, Some((rt_a, crate::TextureFormat::Rgba16Float, 1))),
        Ok(())
    );
    assert!(!registry.has_pending_asset_textures());

    assert_eq!(
        registry.set_texture_binding(handle, target, tex_a),
        Err(ComputeInputError::InputTypeMismatch {
            name: "target".to_string(),
            expected: "a sampled texture",
        })
    );
    assert_eq!(
        registry.set_texture_binding(handle, source, acacia_core::TextureRef::nil()),
        Err(ComputeInputError::NilTexture {
            name: "source".to_string()
        })
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, source, Some((rt_a, crate::TextureFormat::Rgba16Float, 1))),
        Err(ComputeInputError::InputTypeMismatch {
            name: "source".to_string(),
            expected: "a storage texture",
        })
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, target, Some((rt_a, crate::TextureFormat::Rgba32Float, 1))),
        Err(ComputeInputError::StorageFormatMismatch {
            name: "target".to_string(),
            expected: crate::TextureFormat::Rgba16Float,
            found: crate::TextureFormat::Rgba32Float,
        })
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, target, Some((rt_a, crate::TextureFormat::Rgba16Float, 4))),
        Err(ComputeInputError::MultisampledStorageTexture {
            name: "target".to_string()
        })
    );

    let entry = registry.get(handle).unwrap();
    assert_eq!(entry.texture_bindings.get("source").unwrap().texture, tex_a);
    assert_eq!(entry.storage_texture_bindings.get("target"), Some(&rt_a.value()));

    assert!(registry.destroy(handle));
    assert_eq!(
        registry.set_texture_binding(handle, source, tex_a),
        Err(ComputeInputError::InvalidShaderHandle)
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, target, Some((rt_a, crate::TextureFormat::Rgba16Float, 1))),
        Err(ComputeInputError::InvalidShaderHandle)
    );
}

#[test]
fn dropped_handles_share_one_list_per_registry() {
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(empty_package("main", [1, 1, 1]));

    registry.dropped_handles().push(handle);

    assert_eq!(registry.dropped_handles().take(), vec![handle]);
    assert!(registry.dropped_handles().take().is_empty());
    assert!(ComputeShaderRegistry::new().dropped_handles().take().is_empty());
}

#[test]
fn destroy_invalidates_handle_and_reuse_increments_generation() {
    let mut registry = ComputeShaderRegistry::new();
    let first = registry.register_package(empty_package("main", [1, 1, 1]));
    assert!(registry.destroy(first));
    assert!(registry.get(first).is_none());
    assert!(!registry.destroy(first));

    let second = registry.register_package(empty_package("compute", [64, 1, 1]));
    assert_ne!(first, second);
    assert!(registry.get(first).is_none());
    assert!(registry.kernel(second, "compute").is_ok());
}
