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
    assert_eq!(registry.find_kernel(handle, "main"), Some(0));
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

    assert_eq!(registry.find_kernel(handle, "scale"), Some(0));
    assert_eq!(registry.find_kernel(handle, "offset"), Some(1));
    assert_eq!(
        registry.get(handle).unwrap().kernels[1].workgroup_size,
        [32, 2, 1]
    );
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
    assert_eq!(registry.set_float(scalar, "multiplier", 2.5), Ok(()));
    assert_eq!(registry.set_int(scalar, "count", 42), Ok(()));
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
    assert_eq!(registry.set_vector(vector, "color", [1.0, 0.5, 0.25, 1.0]), Ok(()));
    let data = &registry.get(vector).unwrap().uniform_data;
    assert_eq!(f32::from_le_bytes(data[..4].try_into().unwrap()), 1.0);
    assert_eq!(f32::from_le_bytes(data[12..16].try_into().unwrap()), 1.0);
    assert_eq!(
        registry.set_float(vector, "missing", 1.0),
        Err(ComputeParameterError::ParameterNotFound {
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
    let before = registry.get(handle).unwrap().uniform_data.clone();

    assert_eq!(
        registry.set_float(handle, "scalar", f32::NAN),
        Err(ComputeParameterError::NonFiniteValue)
    );
    assert_eq!(
        registry.set_vector(handle, "scalar", [0.0, f32::INFINITY, 0.0, 0.0]),
        Err(ComputeParameterError::NonFiniteValue)
    );
    let too_small = Err(ComputeParameterError::ParameterNotFound {
        name: "scalar".to_string(),
    });
    assert_eq!(registry.set_vector(handle, "scalar", [1.0; 4]), too_small);
    assert_eq!(registry.get(handle).unwrap().uniform_data, before);

    assert!(registry.destroy(handle));
    assert_eq!(
        registry.set_int(handle, "scalar", 1),
        Err(ComputeParameterError::InvalidShaderHandle)
    );
}

#[test]
fn check_kernel_accepts_only_live_shaders_and_their_kernel_indices() {
    let mut registry = ComputeShaderRegistry::new();
    let handle = registry.register_package(empty_package("main", [1, 1, 1]));

    assert!(registry.check_kernel(handle, 0).is_ok());
    assert!(matches!(
        registry.check_kernel(handle, 1),
        Err(ComputeDispatchError::InvalidKernelIndex)
    ));
    assert!(registry.destroy(handle));
    assert!(matches!(
        registry.check_kernel(handle, 0),
        Err(ComputeDispatchError::InvalidShaderHandle)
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

    assert!(registry.check_kernel(handle, 1).is_ok());
    assert!(matches!(
        registry.check_kernel(handle, 0),
        Err(ComputeDispatchError::MissingBufferBinding { name }) if name == "values"
    ));

    assert!(registry.set_buffer_binding(handle, "values", 1));
    assert!(matches!(
        registry.check_kernel(handle, 0),
        Err(ComputeDispatchError::MissingTextureBinding { name }) if name == "source"
    ));

    let source_tex =
        acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeTexture(1));
    assert_eq!(registry.set_texture_binding(handle, "source", source_tex), Ok(()));
    assert!(matches!(
        registry.check_kernel(handle, 0),
        Err(ComputeDispatchError::MissingStorageTextureBinding { name }) if name == "target"
    ));

    let target_tex = Handle::from_parts(0, 1).unwrap();
    assert_eq!(
        registry.set_storage_texture_binding(handle, "target", target_tex, crate::TextureFormat::Rgba16Float, 1),
        Ok(())
    );
    assert!(registry.check_kernel(handle, 0).is_ok());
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
    assert_eq!(registry.set_texture_binding(handle, "source", tex_a), Ok(()));
    assert_eq!(
        registry.set_storage_texture_binding(handle, "target", rt_a, crate::TextureFormat::Rgba16Float, 1),
        Ok(())
    );
    assert!(!registry.has_pending_asset_textures());

    assert_eq!(
        registry.set_texture_binding(handle, "target", tex_a),
        Err(ComputeBindingError::NotATextureBinding {
            name: "target".to_string()
        })
    );
    assert_eq!(
        registry.set_texture_binding(handle, "source", acacia_core::TextureRef::nil()),
        Err(ComputeBindingError::NilTexture {
            name: "source".to_string()
        })
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, "source", rt_a, crate::TextureFormat::Rgba16Float, 1),
        Err(ComputeBindingError::NotAStorageTextureBinding {
            name: "source".to_string()
        })
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, "target", rt_a, crate::TextureFormat::Rgba32Float, 1),
        Err(ComputeBindingError::StorageFormatMismatch {
            name: "target".to_string(),
            expected: crate::TextureFormat::Rgba16Float,
            found: crate::TextureFormat::Rgba32Float,
        })
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, "target", rt_a, crate::TextureFormat::Rgba16Float, 4),
        Err(ComputeBindingError::MultisampledStorageTexture {
            name: "target".to_string()
        })
    );

    let entry = registry.get(handle).unwrap();
    assert_eq!(entry.texture_bindings.get("source").unwrap().texture, tex_a);
    assert_eq!(entry.storage_texture_bindings.get("target"), Some(&rt_a.value()));

    assert!(registry.destroy(handle));
    assert_eq!(
        registry.set_texture_binding(handle, "source", tex_a),
        Err(ComputeBindingError::InvalidShaderHandle)
    );
    assert_eq!(
        registry.set_storage_texture_binding(handle, "target", rt_a, crate::TextureFormat::Rgba16Float, 1),
        Err(ComputeBindingError::InvalidShaderHandle)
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
    assert_eq!(registry.find_kernel(second, "compute"), Some(0));
}
