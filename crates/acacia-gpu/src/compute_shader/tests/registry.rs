#[test]
fn load_with_module_creates_gpu_shader_module() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            @compute @workgroup_size(1)
            fn main() {}
        "#;

    let h = reg
        .load_with_module(source.to_string(), gpu, &mut modules)
        .expect("compute shader module should compile");

    let module = reg.get(h).unwrap().module.expect("module handle");
    assert!(modules.get(module).is_ok());
}

#[test]
fn load_with_module_rejects_invalid_wgsl() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut reg = ComputeShaderRegistry::new();

    let result = reg.load_with_module("this is not wgsl".to_string(), gpu, &mut modules);

    assert!(matches!(result, Err(GpuError::ShaderCompilation(_))));
}

#[test]
fn destroy_with_modules_removes_gpu_shader_module() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut reg = ComputeShaderRegistry::new();
    let h = reg
        .load_with_module(
            "@compute @workgroup_size(1)\nfn main() {}".to_string(),
            gpu,
            &mut modules,
        )
        .unwrap();
    let module = reg.get(h).unwrap().module.unwrap();

    assert!(reg.destroy_with_modules(h, &mut modules, None));
    assert!(modules.get(module).is_err());
}

#[test]
fn multiple_kernels() {
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            @group(0) @binding(0) var<storage, read_write> data: array<f32>;

            @compute @workgroup_size(64)
            fn scale(@builtin(global_invocation_id) id: vec3u) {
                data[id.x] = data[id.x] * 2.0;
            }

            @compute @workgroup_size(32, 2)
            fn offset(@builtin(global_invocation_id) id: vec3u) {
                data[id.x] = data[id.x] + 1.0;
            }
        "#;
    let h = reg.load(source.to_string());
    assert_eq!(reg.find_kernel(h, "scale"), Some(0));
    assert_eq!(reg.find_kernel(h, "offset"), Some(1));
}

#[test]
fn workgroup_size_parsing() {
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            @compute @workgroup_size(8, 8, 1)
            fn blur(@builtin(global_invocation_id) id: vec3u) {}
        "#;
    let h = reg.load(source.to_string());
    let entry = reg.get(h).unwrap();
    assert_eq!(entry.kernels[0].workgroup_size, [8, 8, 1]);
}

#[test]
fn set_float_uniform() {
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            struct Params {
                multiplier: f32,
                count: u32,
            }
            @group(0) @binding(0) var<uniform> params: Params;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
    let h = reg.load(source.to_string());
    assert!(reg.set_float(h, "multiplier", 2.5));
    let entry = reg.get(h).unwrap();
    let &(offset, _) = entry.uniforms.get("multiplier").unwrap();
    let val = f32::from_le_bytes(entry.uniform_data[offset..offset + 4].try_into().unwrap());
    assert!((val - 2.5).abs() < 1e-6);
}

#[test]
fn set_int_uniform() {
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            struct Params {
                count: u32,
            }
            @group(0) @binding(0) var<uniform> params: Params;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
    let h = reg.load(source.to_string());
    assert!(reg.set_int(h, "count", 42));
}

#[test]
fn set_vector_uniform() {
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            struct Params {
                color: vec4f,
            }
            @group(0) @binding(0) var<uniform> params: Params;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
    let h = reg.load(source.to_string());
    assert!(reg.set_vector(h, "color", [1.0, 0.5, 0.25, 1.0]));
    let entry = reg.get(h).unwrap();
    let &(offset, _) = entry.uniforms.get("color").unwrap();
    let x = f32::from_le_bytes(entry.uniform_data[offset..offset + 4].try_into().unwrap());
    let w = f32::from_le_bytes(
        entry.uniform_data[offset + 12..offset + 16]
            .try_into()
            .unwrap(),
    );
    assert!((x - 1.0).abs() < 1e-6);
    assert!((w - 1.0).abs() < 1e-6);
}

#[test]
fn set_param_nonexistent_name() {
    let mut reg = ComputeShaderRegistry::new();
    let source = r#"
            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
    let h = reg.load(source.to_string());
    assert!(!reg.set_float(h, "nonexistent", 1.0));
}

#[test]
fn destroy_and_stale_handle() {
    let mut reg = ComputeShaderRegistry::new();
    let source = "@compute @workgroup_size(1)\nfn main() {}";
    let h = reg.load(source.to_string());
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
    assert!(!reg.destroy(h));
}

#[test]
fn handle_reuse_after_destroy() {
    let mut reg = ComputeShaderRegistry::new();
    let h1 = reg.load("@compute @workgroup_size(1)\nfn main() {}".to_string());
    reg.destroy(h1);
    let h2 = reg.load("@compute @workgroup_size(64)\nfn compute() {}".to_string());
    // h1 is stale
    assert!(reg.get(h1).is_none());
    assert!(reg.get(h2).is_some());
    assert_eq!(reg.find_kernel(h2, "compute"), Some(0));
}
