#[test]
fn load_and_find_kernel() {
    let mut registry = ComputeShaderRegistry::new();
    let source = sources::STORAGE;
    let handle = registry.register_package(baked_compute_package(
        source,
        vec![kernel("main", [64, 1, 1], &[0])],
        Vec::new(),
        vec![ComputeStorageBufferLayout {
            name: "data".to_string(),
            binding: 0,
            read_only: false,
        }],
        Vec::new(),
        Vec::new(),
        0,
    ));
    assert_eq!(registry.find_kernel(handle, "main"), Some(0));
    assert_eq!(registry.find_kernel(handle, "nonexistent"), None);
    assert!(registry.get(handle).unwrap().module.is_none());
}

#[test]
fn parses_storage_and_uniform_bindings() {
    let mut reg = ComputeShaderRegistry::new();
    let source = sources::BINDINGS;

    let handle = reg.register_package(baked_compute_package(
        source,
        vec![kernel("main", [1, 1, 1], &[0, 1, 2])],
        vec![ComputeUniformField {
            name: "multiplier".to_string(),
            offset: 0,
            size: 4,
        }],
        vec![
            ComputeStorageBufferLayout {
                name: "input".to_string(),
                binding: 1,
                read_only: true,
            },
            ComputeStorageBufferLayout {
                name: "output".to_string(),
                binding: 2,
                read_only: false,
            },
        ],
        vec![ComputeUniformLayout {
            name: "params".to_string(),
            binding: 0,
        }],
        Vec::new(),
        4,
    ));
    let entry = reg.get(handle).unwrap();

    assert_eq!(
        entry.uniform_layouts,
        vec![ComputeUniformLayout {
            name: "params".to_string(),
            binding: 0,
        }]
    );
    assert_eq!(
        entry.storage_buffer_layouts,
        vec![
            ComputeStorageBufferLayout {
                name: "input".to_string(),
                binding: 1,
                read_only: true,
            },
            ComputeStorageBufferLayout {
                name: "output".to_string(),
                binding: 2,
                read_only: false,
            },
        ]
    );
}
#[test]
fn dispatch_queue_drain_preserves_pending_capacity() {
    let mut queue = ComputeDispatchQueue::new();
    queue.pending.reserve(4);
    let capacity = queue.pending.capacity();

    queue.push(PendingDispatch {
        shader_handle: ComputeShaderHandle::PLACEHOLDER,
        kernel_index: 0,
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });
    let drained = queue.drain();

    assert_eq!(drained.len(), 1);
    assert!(queue.pending.is_empty());
    assert_eq!(queue.pending.capacity(), capacity);
}

#[test]
fn execute_dispatch_binds_runtime_texture() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let sampler_cache = SamplerCache::new();
    let mut pipeline_cache = PipelineCache::new();
    let mut queue = ComputeDispatchQueue::new();
    let source = sources::TEXTURE;
    let shader = shaders
        .load_package(
            baked_compute_package(
                source,
                vec![kernel("main", [1, 1, 1], &[0, 1])],
                Vec::new(),
                vec![ComputeStorageBufferLayout {
                    name: "output".to_string(),
                    binding: 1,
                    read_only: false,
                }],
                Vec::new(),
                vec![ComputeTextureLayout {
                    name: "source_tex".to_string(),
                    binding: 0,
                    sample_type: TextureSampleClass::Float,
                }],
                0,
            ),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let texture = runtime_textures
        .create(2, 3, crate::TextureFormat::Rgba8Unorm, gpu.limits())
        .unwrap();
    let output = compute_buffers
        .create(2, 4, crate::ComputeBufferType::Default)
        .unwrap();
    assert_eq!(
        shaders.set_texture_binding(
            shader,
            "source_tex",
            acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeTexture(
                texture.value()
            ))
        ),
        Ok(())
    );
    assert!(shaders.set_buffer_binding(shader, "output", output.value()));
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: 0,
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });

    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
        .unwrap();
    assert!(compute_buffers
        .sync_gpu_to_cpu(output, &gpu, &buffer_store)
        .unwrap());
    let values = compute_buffers
        .get_data(output)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| u32::from_le_bytes(bytes))
        .collect::<Vec<_>>();
    assert_eq!(values, vec![2, 3]);
    assert!(
        crate::engine::RuntimeTextureState::of(runtime_textures.get(texture).unwrap())
            .gpu_texture
            .is_some()
    );
}

#[test]
fn multi_kernel_dispatch_only_requires_used_bindings() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let sampler_cache = SamplerCache::new();
    let mut pipeline_cache = PipelineCache::new();
    let mut queue = ComputeDispatchQueue::new();
    let source = sources::MULTI_KERNEL;
    let shader = shaders
        .load_package(
            baked_compute_package(
                source,
                vec![
                    kernel("use_first", [1, 1, 1], &[0]),
                    kernel("use_second", [1, 1, 1], &[1]),
                ],
                Vec::new(),
                vec![
                    ComputeStorageBufferLayout {
                        name: "first".to_string(),
                        binding: 0,
                        read_only: false,
                    },
                    ComputeStorageBufferLayout {
                        name: "second".to_string(),
                        binding: 1,
                        read_only: false,
                    },
                ],
                Vec::new(),
                Vec::new(),
                0,
            ),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let first = compute_buffers
        .create(1, 4, crate::ComputeBufferType::Default)
        .unwrap();
    assert!(compute_buffers.set_data(first, &1u32.to_le_bytes()));
    assert!(shaders.set_buffer_binding(shader, "first", first.value()));
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: shaders.find_kernel(shader, "use_first").unwrap(),
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });

    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
        .unwrap();
    assert!(compute_buffers
        .sync_gpu_to_cpu(first, &gpu, &buffer_store)
        .unwrap());
    let value = u32::from_le_bytes(compute_buffers.get_data(first).unwrap().try_into().unwrap());
    assert_eq!(value, 11);
}

#[test]
fn multi_kernel_binding_filter_follows_helper_calls() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let sampler_cache = SamplerCache::new();
    let mut pipeline_cache = PipelineCache::new();
    let mut queue = ComputeDispatchQueue::new();
    let source = sources::HELPER_CALLS;
    let shader = shaders
        .load_package(
            baked_compute_package(
                source,
                vec![
                    kernel("use_first_indirectly", [1, 1, 1], &[0]),
                    kernel("use_second", [1, 1, 1], &[1]),
                ],
                Vec::new(),
                vec![
                    ComputeStorageBufferLayout {
                        name: "first".to_string(),
                        binding: 0,
                        read_only: false,
                    },
                    ComputeStorageBufferLayout {
                        name: "second".to_string(),
                        binding: 1,
                        read_only: false,
                    },
                ],
                Vec::new(),
                Vec::new(),
                0,
            ),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let first = compute_buffers
        .create(1, 4, crate::ComputeBufferType::Default)
        .unwrap();
    assert!(compute_buffers.set_data(first, &2u32.to_le_bytes()));
    assert!(shaders.set_buffer_binding(shader, "first", first.value()));
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: shaders.find_kernel(shader, "use_first_indirectly").unwrap(),
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });

    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
        .unwrap();
    assert!(compute_buffers
        .sync_gpu_to_cpu(first, &gpu, &buffer_store)
        .unwrap());
    let value = u32::from_le_bytes(compute_buffers.get_data(first).unwrap().try_into().unwrap());
    assert_eq!(value, 32);
}

#[test]
fn execute_dispatch_uploads_buffers_and_creates_pipeline() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let sampler_cache = SamplerCache::new();
    let mut pipeline_cache = PipelineCache::new();
    let mut queue = ComputeDispatchQueue::new();
    let source = sources::INCREMENT;
    let shader = shaders
        .load_package(
            baked_compute_package(
                source,
                vec![kernel("main", [1, 1, 1], &[0])],
                Vec::new(),
                vec![ComputeStorageBufferLayout {
                    name: "data".to_string(),
                    binding: 0,
                    read_only: false,
                }],
                Vec::new(),
                Vec::new(),
                0,
            ),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let buffer = compute_buffers
        .create(4, 4, crate::ComputeBufferType::Default)
        .unwrap();
    let data = [1u32, 2, 3, 4]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    assert!(compute_buffers.set_data(buffer, &data));
    assert!(shaders.set_buffer_binding(shader, "data", buffer.value()));
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: 0,
        size: ComputeDispatchSize::Groups([4, 1, 1]),
    });

    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    let executed =
        execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
            .unwrap();

    assert_eq!(executed, 1);
    assert!(compute_buffers
        .sync_gpu_to_cpu(buffer, &gpu, &buffer_store)
        .unwrap());
    let values = compute_buffers
        .get_data(buffer)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| u32::from_le_bytes(bytes))
        .collect::<Vec<_>>();
    assert_eq!(values, vec![2, 3, 4, 5]);
    assert!(compute_buffers.get(buffer).unwrap().gpu_buffer.is_some());
    assert!(!compute_buffers.get(buffer).unwrap().dirty);
    let kernel = &shaders.get(shader).unwrap().kernels[0];
    assert!(kernel.bind_group_layout.is_some());
    assert!(kernel.pipeline.is_some());
}

#[test]
fn indirect_arguments_must_be_three_aligned_counts_inside_an_indirect_arguments_buffer() {
    let mut buffers = ComputeBufferRegistry::new();
    let args = buffers
        .create(3, 4, crate::ComputeBufferType::IndirectArguments)
        .unwrap();
    let plain = buffers.create(3, 4, crate::ComputeBufferType::Default).unwrap();
    let removed = buffers
        .create(3, 4, crate::ComputeBufferType::IndirectArguments)
        .unwrap();
    assert!(buffers.destroy(removed));

    assert!(check_indirect_arguments(&buffers, args, 0).is_ok());
    assert!(matches!(
        check_indirect_arguments(&buffers, removed, 0),
        Err(ComputeDispatchError::InvalidIndirectBuffer)
    ));
    assert!(matches!(
        check_indirect_arguments(&buffers, plain, 0),
        Err(ComputeDispatchError::IndirectBufferNotIndirectArguments)
    ));
    assert!(matches!(
        check_indirect_arguments(&buffers, args, 2),
        Err(ComputeDispatchError::MisalignedIndirectOffset { offset: 2 })
    ));
    assert!(matches!(
        check_indirect_arguments(&buffers, args, 4),
        Err(ComputeDispatchError::IndirectArgumentsOutOfRange { offset: 4, size: 12 })
    ));
    assert!(matches!(
        check_indirect_arguments(&buffers, args, u64::MAX - 3),
        Err(ComputeDispatchError::IndirectArgumentsOutOfRange { size: 12, .. })
    ));
}

#[test]
fn indirect_dispatch_reads_its_workgroup_counts_from_the_arguments_buffer() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let sampler_cache = SamplerCache::new();
    let mut pipeline_cache = PipelineCache::new();
    let mut queue = ComputeDispatchQueue::new();
    let shader = shaders
        .load_package(
            baked_compute_package(
                sources::INCREMENT,
                vec![kernel("main", [1, 1, 1], &[0])],
                Vec::new(),
                vec![ComputeStorageBufferLayout {
                    name: "data".to_string(),
                    binding: 0,
                    read_only: false,
                }],
                Vec::new(),
                Vec::new(),
                0,
            ),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let buffer = compute_buffers
        .create(4, 4, crate::ComputeBufferType::Default)
        .unwrap();
    let data = [1u32, 2, 3, 4]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    assert!(compute_buffers.set_data(buffer, &data));
    assert!(shaders.set_buffer_binding(shader, "data", buffer.value()));
    let args = compute_buffers
        .create(4, 4, crate::ComputeBufferType::IndirectArguments)
        .unwrap();
    let counts = [9u32, 2, 1, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    assert!(compute_buffers.set_data(args, &counts));
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: 0,
        size: ComputeDispatchSize::Indirect { buffer: args, offset: 4 },
    });

    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    let executed =
        execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
            .unwrap();

    assert_eq!(executed, 1);
    assert!(compute_buffers
        .sync_gpu_to_cpu(buffer, &gpu, &buffer_store)
        .unwrap());
    let values = compute_buffers
        .get_data(buffer)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| u32::from_le_bytes(bytes))
        .collect::<Vec<_>>();
    assert_eq!(values, vec![2, 3, 3, 4], "two workgroups ran, read from offset 4");
}

#[test]
fn indirect_dispatch_of_a_destroyed_arguments_buffer_fails_and_keeps_the_rest_queued() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut compute_buffers = ComputeBufferRegistry::new();
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let sampler_cache = SamplerCache::new();
    let mut pipeline_cache = PipelineCache::new();
    let mut queue = ComputeDispatchQueue::new();
    let shader = shaders
        .load_package(
            baked_compute_package(
                sources::INCREMENT,
                vec![kernel("main", [1, 1, 1], &[0])],
                Vec::new(),
                vec![ComputeStorageBufferLayout {
                    name: "data".to_string(),
                    binding: 0,
                    read_only: false,
                }],
                Vec::new(),
                Vec::new(),
                0,
            ),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let buffer = compute_buffers
        .create(1, 4, crate::ComputeBufferType::Default)
        .unwrap();
    assert!(shaders.set_buffer_binding(shader, "data", buffer.value()));
    let args = compute_buffers
        .create(3, 4, crate::ComputeBufferType::IndirectArguments)
        .unwrap();
    assert!(compute_buffers.destroy(args));
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: 0,
        size: ComputeDispatchSize::Indirect { buffer: args, offset: 0 },
    });
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: 0,
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });

    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        runtime_render_textures: &mut runtime_render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    let result = execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context);

    assert!(matches!(result, Err(ComputeDispatchError::InvalidIndirectBuffer)));
    assert_eq!(queue.drain().len(), 1, "the dispatch after the failed one stays queued");
}
