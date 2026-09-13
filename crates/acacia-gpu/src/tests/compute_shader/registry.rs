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
    assert!(registry.set_float(scalar, "multiplier", 2.5));
    assert!(registry.set_int(scalar, "count", 42));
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
    assert!(registry.set_vector(vector, "color", [1.0, 0.5, 0.25, 1.0]));
    let data = &registry.get(vector).unwrap().uniform_data;
    assert_eq!(f32::from_le_bytes(data[..4].try_into().unwrap()), 1.0);
    assert_eq!(f32::from_le_bytes(data[12..16].try_into().unwrap()), 1.0);
    assert!(!registry.set_float(vector, "missing", 1.0));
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
