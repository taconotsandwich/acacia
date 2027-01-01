use super::*;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

/// A package with the kernels, uniform fields, storage buffers, sampled
/// textures and storage textures named, without a module to run.
fn package(
    kernels: &[&str],
    fields: &[(&str, usize)],
    buffers: &[&str],
    textures: &[&str],
    storage_textures: &[(&str, crate::TextureFormat)],
) -> ComputeShaderPackage {
    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [3; 32],
            artifact_digest: [3; 32],
            interface_digest: [3; 32],
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: Arc::from([]),
                backend_abi: Arc::from([]),
            },
        }],
        kernels
            .iter()
            .zip(1..)
            .map(|(name, local)| crate::api::ShaderEntryPoint {
                stage: ShaderStage::Compute,
                name: name.to_string(),
                id: ShaderEntryPointId::new(1, local).unwrap(),
            })
            .collect(),
        Vec::new(),
    )
    .unwrap();
    let mut binding = 0..;
    let mut offset = 0;
    let uniforms: Vec<_> = fields
        .iter()
        .map(|&(name, size)| {
            let field = ComputeUniformField {
                name: name.to_string(),
                offset,
                size,
            };
            offset += size;
            field
        })
        .collect();
    let blocks = if uniforms.is_empty() {
        Vec::new()
    } else {
        vec![ComputeUniformLayout {
            name: "parameters".to_string(),
            binding: binding.next().unwrap(),
        }]
    };
    let metadata = ComputeShaderMetadata::new(
        kernels.iter().map(|name| kernel(name, [1, 1, 1], &[])).collect(),
        uniforms,
        buffers
            .iter()
            .map(|name| ComputeStorageBufferLayout {
                name: name.to_string(),
                binding: binding.next().unwrap(),
                read_only: false,
            })
            .collect(),
        blocks,
        textures
            .iter()
            .map(|name| ComputeTextureLayout {
                name: name.to_string(),
                binding: binding.next().unwrap(),
                sample_type: TextureSampleClass::Float,
            })
            .collect(),
        storage_textures
            .iter()
            .map(|&(name, format)| ComputeStorageTextureLayout {
                name: name.to_string(),
                binding: binding.next().unwrap(),
                format,
            })
            .collect(),
        offset,
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

#[test]
fn kernels_find_their_name_in_the_reloaded_package() {
    let mut registry = ComputeShaderRegistry::new();
    let shader = registry.register_package(package(&["move_all", "draw"], &[], &[], &[], &[]));
    let move_all = registry.kernel(shader, "move_all").unwrap();
    let draw = registry.kernel(shader, "draw").unwrap();

    registry
        .replace_package(shader, package(&["draw", "sort"], &[], &[], &[], &[]), None)
        .unwrap();
    assert_eq!(registry.kernel_entry(shader, draw).unwrap().name, "draw");
    assert_eq!(registry.kernel(shader, "draw").unwrap(), draw);
    let sort = registry.kernel(shader, "sort").unwrap();
    assert_eq!(registry.kernel_entry(shader, sort).unwrap().name, "sort");
    assert!(matches!(
        registry.check_kernel(shader, move_all),
        Err(ComputeQueueError::KernelNotFound { name }) if name == "move_all"
    ));
    assert!(registry.kernel(shader, "move_all").is_err());

    registry
        .replace_package(shader, package(&["move_all"], &[], &[], &[], &[]), None)
        .unwrap();
    assert!(registry.check_kernel(shader, move_all).is_ok());
}

#[test]
fn inputs_keep_what_was_set_while_their_kind_and_size_stay() {
    use crate::TextureFormat::{Rgba16Float, Rgba32Float};

    let mut registry = ComputeShaderRegistry::new();
    let shader = registry.register_package(package(
        &["main"],
        &[("speed", 4), ("count", 4), ("tint", 16)],
        &["particles", "gone"],
        &["source"],
        &[("target", Rgba16Float), ("mask", Rgba16Float)],
    ));
    let input = |registry: &ComputeShaderRegistry, name: &str| registry.input(shader, name).unwrap();
    let (speed, count, tint) = (
        input(&registry, "speed"),
        input(&registry, "count"),
        input(&registry, "tint"),
    );
    registry.set_float(shader, speed, 2.5).unwrap();
    registry.set_int(shader, count, 7).unwrap();
    registry.set_vector(shader, tint, [1.0; 4]).unwrap();
    let buffer = Handle::from_parts(4, 1).unwrap();
    for name in ["particles", "gone"] {
        let buffer_input = input(&registry, name);
        registry.set_buffer_binding(shader, buffer_input, Some(buffer)).unwrap();
    }
    let source = input(&registry, "source");
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(5));
    registry.set_texture_binding(shader, source, texture).unwrap();
    let render_texture = Handle::from_parts(6, 1).unwrap();
    for name in ["target", "mask"] {
        let storage = input(&registry, name);
        registry
            .set_storage_texture_binding(shader, storage, Some((render_texture, Rgba16Float, 1)))
            .unwrap();
    }
    let gone = input(&registry, "gone");

    registry
        .replace_package(
            shader,
            package(
                &["main"],
                &[("count", 4), ("speed", 4), ("tint", 4)],
                &["particles"],
                &["source"],
                &[("mask", Rgba32Float), ("target", Rgba16Float)],
            ),
            None,
        )
        .unwrap();

    let entry = registry.get(shader).unwrap();
    assert_eq!(entry.uniform_data[..4], 7i32.to_le_bytes());
    assert_eq!(entry.uniform_data[4..8], 2.5f32.to_le_bytes());
    assert_eq!(
        entry.uniform_data[8..],
        [0; 4],
        "a field of another size starts at zero"
    );
    assert!(entry.uniform_dirty);
    assert_eq!(
        entry.buffer_bindings,
        HashMap::from([("particles".to_string(), buffer.value())])
    );
    assert_eq!(entry.texture_bindings["source"].texture, texture);
    assert_eq!(
        entry.storage_texture_bindings,
        HashMap::from([("target".to_string(), render_texture.value())])
    );

    registry.set_float(shader, speed, 4.0).unwrap();
    assert_eq!(registry.get(shader).unwrap().uniform_data[4..8], 4.0f32.to_le_bytes());
    assert_eq!(
        registry.set_buffer_binding(shader, gone, Some(buffer)),
        Err(ComputeInputError::InputNotFound {
            name: "gone".to_string()
        })
    );
}

#[test]
fn a_reload_forgets_the_asset_textures_of_inputs_it_drops() {
    let mut registry = ComputeShaderRegistry::new();
    let shader = registry.register_package(package(&["main"], &[], &[], &["kept", "dropped", "waiting"], &[]));
    let textures = [(); 3].map(|()| texture_ref_from_parts(TextureRefParts::Texture(AssetId::new())));
    for (name, texture) in ["kept", "dropped", "waiting"].into_iter().zip(textures) {
        let input = registry.input(shader, name).unwrap();
        registry.set_texture_binding(shader, input, texture).unwrap();
    }
    for (name, texture, id) in [("kept", textures[0], 1), ("dropped", textures[1], 2)] {
        let resolved = Handle::from_parts(id, 1).unwrap();
        assert!(registry.set_resolved_asset_texture(shader, name, texture, resolved, true, None));
    }

    registry
        .replace_package(shader, package(&["main"], &[], &[], &["kept"], &[]), None)
        .unwrap();

    assert!(!registry.has_pending_asset_textures());
    assert_eq!(registry.retired_textures, [Handle::from_parts(2, 1).unwrap()]);
    assert_eq!(
        registry.get(shader).unwrap().texture_bindings["kept"].resolved,
        Handle::from_parts(1, 1)
    );
}

#[test]
fn a_handle_of_another_shader_is_refused() {
    let mut registry = ComputeShaderRegistry::new();
    let first = registry.register_package(package(&["main"], &[("speed", 4)], &[], &[], &[]));
    let second = registry.register_package(package(&["main"], &[("speed", 4)], &[], &[], &[]));
    let speed = registry.input(first, "speed").unwrap();

    assert_eq!(
        registry.set_float(second, speed, 1.0),
        Err(ComputeInputError::ForeignInput)
    );
    assert_eq!(registry.get(second).unwrap().uniform_data, [0; 4]);
}

#[test]
fn a_uniform_field_shares_no_name_with_a_resource() {
    let field = ComputeUniformField {
        name: "particles".to_string(),
        offset: 0,
        size: 4,
    };
    let metadata = |buffer: &str, block: &str| {
        ComputeShaderMetadata::new(
            vec![kernel("main", [1, 1, 1], &[0, 1])],
            vec![field.clone()],
            vec![ComputeStorageBufferLayout {
                name: buffer.to_string(),
                binding: 1,
                read_only: true,
            }],
            vec![ComputeUniformLayout {
                name: block.to_string(),
                binding: 0,
            }],
            Vec::new(),
            Vec::new(),
            4,
        )
    };
    assert_eq!(
        metadata("particles", "parameters"),
        Err(ComputeShaderPackageError::DuplicateName {
            name: "particles".to_string()
        })
    );
    assert!(metadata("other", "particles").is_ok());
}

#[test]
fn reloading_makes_the_next_module_and_frees_what_the_old_package_owned() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let baked = || {
        baked_compute_package(
            sources::EMPTY,
            vec![kernel("main", [1, 1, 1], &[])],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            0,
        )
    };
    let mut modules = ShaderModuleStore::new();
    let mut registry = ComputeShaderRegistry::new();
    let shader = registry.load_package(baked(), &gpu, &mut modules).unwrap();
    let source = AssetId::new();
    registry.register_package(baked());
    assert!(registry.sources().is_empty());
    registry.set_source(shader, source);
    let first = registry.get(shader).unwrap().module.unwrap();

    let reload = |registry: &mut ComputeShaderRegistry, modules: &mut ShaderModuleStore| {
        registry
            .reload_package(
                shader,
                baked(),
                &gpu,
                ComputeShaderStores {
                    shader_modules: modules,
                    bind_groups: None,
                    buffers: None,
                    pipelines: None,
                },
            )
            .unwrap()
    };
    assert!(reload(&mut registry, &mut modules));
    let second = registry.get(shader).unwrap().module.unwrap();
    assert_ne!(first, second);
    assert!(modules.get(first).is_err());
    assert!(modules.get(second).is_ok());
    assert_eq!(registry.sources(), [(shader, source)]);

    assert!(registry.destroy(shader));
    assert!(!reload(&mut registry, &mut modules));
}
