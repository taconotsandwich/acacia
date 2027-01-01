fn storage_layout(name: &str, binding: u32, format: crate::TextureFormat) -> ComputeStorageTextureLayout {
    ComputeStorageTextureLayout {
        name: name.to_string(),
        binding,
        format,
    }
}

fn storage_metadata(
    bindings: &[u32],
    textures: Vec<ComputeTextureLayout>,
    storage_textures: Vec<ComputeStorageTextureLayout>,
) -> Result<ComputeShaderMetadata, ComputeShaderPackageError> {
    ComputeShaderMetadata::new(
        vec![kernel("main", [8, 8, 1], bindings)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        textures,
        storage_textures,
        0,
    )
}

#[test]
fn metadata_keeps_storage_textures_whose_format_every_backend_can_store() {
    for format in [
        crate::TextureFormat::Rgba8Unorm,
        crate::TextureFormat::Rgba16Float,
        crate::TextureFormat::R32Float,
        crate::TextureFormat::Rgba32Float,
    ] {
        let layouts = vec![storage_layout("image", 0, format)];
        let metadata = storage_metadata(&[0], Vec::new(), layouts.clone()).unwrap();
        assert_eq!(metadata.storage_textures(), layouts);
    }
}

#[test]
fn metadata_refuses_storage_textures_whose_format_not_every_backend_can_store() {
    for format in [
        crate::TextureFormat::Rgba8UnormSrgb,
        crate::TextureFormat::Rg11B10Ufloat,
        crate::TextureFormat::Rg8Unorm,
        crate::TextureFormat::R8Unorm,
        crate::TextureFormat::Rg16Float,
        crate::TextureFormat::Depth32Float,
    ] {
        assert_eq!(
            storage_metadata(&[0], Vec::new(), vec![storage_layout("image", 0, format)]),
            Err(ComputeShaderPackageError::UnsupportedStorageTextureFormat {
                name: "image".to_string(),
                format,
            })
        );
    }
}

#[test]
fn metadata_refuses_a_storage_texture_that_shares_a_name_or_binding() {
    let sampled = ComputeTextureLayout {
        name: "source".to_string(),
        binding: 0,
        sample_type: TextureSampleClass::Float,
    };
    let rgba16 = crate::TextureFormat::Rgba16Float;
    assert_eq!(
        storage_metadata(
            &[0, 1],
            vec![sampled.clone()],
            vec![storage_layout("source", 1, rgba16)]
        ),
        Err(ComputeShaderPackageError::DuplicateName {
            name: "source".to_string()
        })
    );
    assert_eq!(
        storage_metadata(&[0], vec![sampled], vec![storage_layout("image", 0, rgba16)]),
        Err(ComputeShaderPackageError::DuplicateBinding { binding: 0 })
    );
    assert_eq!(
        storage_metadata(
            &[0],
            Vec::new(),
            vec![storage_layout("image", 0, rgba16), storage_layout("mask", 0, rgba16)]
        ),
        Err(ComputeShaderPackageError::DuplicateBinding { binding: 0 })
    );
}

#[test]
fn metadata_refuses_a_kernel_binding_no_layout_declares_beside_storage_textures() {
    let layouts = vec![storage_layout("image", 0, crate::TextureFormat::R32Float)];
    assert_eq!(
        storage_metadata(&[0, 1], Vec::new(), layouts),
        Err(ComputeShaderPackageError::UnknownKernelBinding {
            kernel: "main".to_string(),
            binding: 1,
        })
    );
}

/// A compute package for `gpu`'s backend whose kernel `main` uses
/// `bindings`, with the storage textures `image` (binding 0, `Rgba16Float`)
/// and `mask` (binding 1, `R32Float`).
fn mock_storage_package(gpu: &GpuDevice, bindings: &[u32]) -> ComputeShaderPackage {
    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [7; 32],
            artifact_digest: [7; 32],
            interface_digest: [7; 32],
            artifact: ShaderArtifact {
                backend: gpu.backend().id,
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
    let metadata = storage_metadata(
        bindings,
        Vec::new(),
        vec![
            storage_layout("image", 0, crate::TextureFormat::Rgba16Float),
            storage_layout("mask", 1, crate::TextureFormat::R32Float),
        ],
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

/// The stores a dispatch reads, on the mock device that records each
/// compute pass it is given.
struct StorageDispatch {
    fixture: crate::test_helpers::backend::Fixture,
    gpu: GpuDevice,
    modules: ShaderModuleStore,
    shaders: ComputeShaderRegistry,
    compute_buffers: ComputeBufferRegistry,
    bind_groups: BindGroupStore,
    buffer_store: BufferStore,
    texture_store: TextureStore,
    runtime_textures: RuntimeTextureRegistry,
    runtime_render_textures: RuntimeRenderTextureRegistry,
    sampler_cache: SamplerCache,
    pipeline_cache: PipelineCache,
    shader: ComputeShaderHandle,
}

impl StorageDispatch {
    fn new(bindings: &[u32]) -> Self {
        let fixture = crate::test_helpers::backend::Fixture::with_resources();
        let gpu = fixture.gpu.clone().with_pipeline_waiting(true);
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let shader = shaders
            .load_package(mock_storage_package(&gpu, bindings), &gpu, &mut modules)
            .unwrap();
        Self {
            fixture,
            gpu,
            modules,
            shaders,
            compute_buffers: ComputeBufferRegistry::new(),
            bind_groups: BindGroupStore::new(),
            buffer_store: BufferStore::new(),
            texture_store: TextureStore::new(),
            runtime_textures: RuntimeTextureRegistry::new(),
            runtime_render_textures: RuntimeRenderTextureRegistry::new(),
            sampler_cache: SamplerCache::new(),
            pipeline_cache: PipelineCache::new(),
            shader,
        }
    }

    /// Binds a new 4x4 render texture of `format` to `name`.
    fn bind(&mut self, name: &str, format: crate::TextureFormat) -> Handle<crate::RuntimeRenderTextureEntry> {
        let texture = self.runtime_render_textures.create(4, 4, format).unwrap();
        let input = self.shaders.input(self.shader, name).unwrap();
        assert_eq!(
            self.shaders
                .set_storage_texture_binding(self.shader, input, Some((texture, format, 1))),
            Ok(())
        );
        texture
    }

    /// Binds `texture` to `name` past the checks of a setter, as a texture
    /// that changed after it was bound would be.
    fn bind_unchecked(&mut self, name: &str, texture: Handle<crate::RuntimeRenderTextureEntry>) {
        self.shaders
            .get_mut(self.shader)
            .unwrap()
            .storage_texture_bindings
            .insert(name.to_string(), texture.value());
    }

    fn dispatch(&mut self) -> Result<usize, ComputeDispatchError> {
        let mut queue = ComputeDispatchQueue::new();
        queue.push(PendingDispatch {
            shader_handle: self.shader,
            kernel: self.shaders.kernel(self.shader, "main").unwrap(),
            size: ComputeDispatchSize::Groups([2, 3, 1]),
        });
        let mut context = ComputeDispatchContext {
            gpu: &self.gpu,
            shader_modules: &self.modules,
            bind_groups: &mut self.bind_groups,
            buffer_store: &mut self.buffer_store,
            texture_store: &mut self.texture_store,
            runtime_textures: &mut self.runtime_textures,
            runtime_render_textures: &mut self.runtime_render_textures,
            sampler_cache: &self.sampler_cache,
            pipeline_cache: &mut self.pipeline_cache,
        };
        execute_compute_dispatches(&mut queue, &mut self.shaders, &mut self.compute_buffers, &mut context)
    }

    fn color_texture(&self, texture: Handle<crate::RuntimeRenderTextureEntry>) -> Option<crate::GpuTextureId> {
        crate::engine::RuntimeRenderTextureState::of(self.runtime_render_textures.get(texture).unwrap()).color_texture
    }

    /// The layout entries the kernel's bind group was made from.
    fn kernel_layout_entries(&self) -> Vec<acacia_rhi::BindGroupLayoutEntry> {
        let layout = self.shaders.get(self.shader).unwrap().kernels[0]
            .bind_group_layout
            .expect("the dispatch made the kernel's bind group layout");
        self.bind_groups.get_layout(layout).unwrap().entries.to_vec()
    }

    fn dispatched_groups(&self) -> Vec<[u32; 3]> {
        self.fixture
            .raw
            .state()
            .compute
            .iter()
            .filter_map(|command| match command {
                acacia_rhi::ComputeCommand::DispatchWorkgroups(groups) => Some(*groups),
                _ => None,
            })
            .collect()
    }
}

/// Asserts that `result` failed with an error naming the binding `image`
/// that `check` accepts.
#[track_caller]
fn assert_image_error<T: std::fmt::Debug>(
    result: Result<T, ComputeDispatchError>,
    check: impl FnOnce(&ComputeDispatchError) -> Option<&String>,
) {
    let error = result.unwrap_err();
    assert_eq!(check(&error).map(String::as_str), Some("image"), "{error}");
}

fn missing(error: &ComputeDispatchError) -> Option<&String> {
    match error {
        ComputeDispatchError::Queue(ComputeQueueError::InputNotSet { name }) => Some(name),
        _ => None,
    }
}

fn invalid(error: &ComputeDispatchError) -> Option<&String> {
    match error {
        ComputeDispatchError::InvalidStorageTextureHandle { name } => Some(name),
        _ => None,
    }
}

fn multisampled(error: &ComputeDispatchError) -> Option<&String> {
    match error {
        ComputeDispatchError::MultisampledStorageTexture { name } => Some(name),
        _ => None,
    }
}

/// A format mismatch where the binding declares `Rgba16Float` and the
/// texture is `Rgba32Float`.
fn rgba32_for_rgba16(error: &ComputeDispatchError) -> Option<&String> {
    match error {
        ComputeDispatchError::StorageTextureFormatMismatch {
            name,
            expected: acacia_rhi::TextureFormat::Rgba16Float,
            found: acacia_rhi::TextureFormat::Rgba32Float,
        } => Some(name),
        _ => None,
    }
}

fn write_only_entry(binding: u32, format: acacia_rhi::TextureFormat) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::COMPUTE,
        ty: acacia_rhi::BindingType::StorageTexture {
            access: acacia_rhi::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: acacia_rhi::TextureViewDimension::D2,
        },
        count: None,
    }
}

#[test]
fn storage_texture_binding_takes_only_a_live_shaders_own_storage_texture_and_a_live_texture() {
    let mut fixture = StorageDispatch::new(&[0, 1]);
    let texture = fixture
        .runtime_render_textures
        .create(4, 4, crate::TextureFormat::Rgba16Float)
        .unwrap();
    let shader = fixture.shader;
    let bound = Some((texture, crate::TextureFormat::Rgba16Float, 1));
    let image = fixture.shaders.input(shader, "image").unwrap();
    assert_eq!(fixture.shaders.set_storage_texture_binding(shader, image, bound), Ok(()));
    assert_eq!(
        fixture.shaders.input(shader, "missing"),
        Err(ComputeInputError::InputNotFound {
            name: "missing".to_string()
        })
    );
    assert_eq!(
        fixture.shaders.set_storage_texture_binding(shader, image, None),
        Err(ComputeInputError::InvalidRenderTexture {
            name: "image".to_string()
        })
    );
    assert_eq!(
        fixture.shaders.get(shader).unwrap().storage_texture_bindings,
        HashMap::from([("image".to_string(), texture.value())])
    );

    assert!(fixture.shaders.destroy_with_modules(shader, &mut fixture.modules, None));
    assert_eq!(
        fixture.shaders.set_storage_texture_binding(shader, image, bound),
        Err(ComputeInputError::InvalidShaderHandle)
    );
}

#[test]
fn direct_dispatch_writes_the_bound_render_textures() {
    let mut fixture = StorageDispatch::new(&[0, 1]);
    let image = fixture.bind("image", crate::TextureFormat::Rgba16Float);
    let mask = fixture.bind("mask", crate::TextureFormat::R32Float);
    assert_eq!(fixture.color_texture(image), None);

    assert_eq!(fixture.dispatch().unwrap(), 1);

    assert!(fixture.color_texture(image).is_some());
    assert!(fixture.color_texture(mask).is_some());
    assert_eq!(
        fixture.kernel_layout_entries(),
        [
            write_only_entry(0, acacia_rhi::TextureFormat::Rgba16Float),
            write_only_entry(1, acacia_rhi::TextureFormat::R32Float),
        ]
    );
    assert_eq!(fixture.dispatched_groups(), [[2, 3, 1]]);
}

#[test]
fn direct_dispatch_needs_only_the_storage_textures_its_kernel_uses() {
    let mut fixture = StorageDispatch::new(&[1]);
    let mask = fixture.bind("mask", crate::TextureFormat::R32Float);

    assert_eq!(fixture.dispatch().unwrap(), 1);

    assert!(fixture.color_texture(mask).is_some());
    assert_eq!(
        fixture.kernel_layout_entries(),
        [write_only_entry(1, acacia_rhi::TextureFormat::R32Float)]
    );
}

#[test]
fn direct_dispatch_refuses_an_unbound_storage_texture() {
    let mut fixture = StorageDispatch::new(&[0, 1]);
    fixture.bind("mask", crate::TextureFormat::R32Float);
    assert_image_error(fixture.dispatch(), missing);
    assert!(fixture.dispatched_groups().is_empty());
}

#[test]
fn direct_dispatch_refuses_a_render_texture_handle_that_names_nothing() {
    let mut fixture = StorageDispatch::new(&[0]);
    fixture.bind_unchecked("image", Handle::PLACEHOLDER);
    assert_image_error(fixture.dispatch(), invalid);

    fixture.bind("image", crate::TextureFormat::Rgba16Float);
    fixture.runtime_render_textures = RuntimeRenderTextureRegistry::new();
    assert_image_error(fixture.dispatch(), invalid);
    assert!(fixture.dispatched_groups().is_empty());
}

#[test]
fn direct_dispatch_refuses_a_render_texture_of_another_format() {
    let mut fixture = StorageDispatch::new(&[0]);
    let texture = fixture
        .runtime_render_textures
        .create(4, 4, crate::TextureFormat::Rgba32Float)
        .unwrap();
    let image = fixture.shaders.input(fixture.shader, "image").unwrap();
    assert_eq!(
        fixture.shaders.set_storage_texture_binding(
            fixture.shader,
            image,
            Some((texture, crate::TextureFormat::Rgba32Float, 1))
        ),
        Err(ComputeInputError::StorageFormatMismatch {
            name: "image".to_string(),
            expected: crate::TextureFormat::Rgba16Float,
            found: crate::TextureFormat::Rgba32Float,
        })
    );
    fixture.bind_unchecked("image", texture);
    assert_image_error(fixture.dispatch(), rgba32_for_rgba16);
    assert_eq!(fixture.color_texture(texture), None);
}

#[test]
fn direct_dispatch_refuses_a_multisampled_render_texture() {
    let mut fixture = StorageDispatch::new(&[0]);
    let texture = fixture.bind("image", crate::TextureFormat::Rgba16Float);
    let entry = fixture.runtime_render_textures.get_mut(texture).unwrap();
    crate::engine::RuntimeRenderTextureState::of_mut(entry).sample_count = 4;
    assert_image_error(fixture.dispatch(), multisampled);
    assert_eq!(fixture.color_texture(texture), None);
}

/// A 4x4 texture of `format` in `textures`, made the way a render graph
/// makes the texture a compute pass writes.
fn graph_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    format: acacia_rhi::TextureFormat,
) -> crate::GpuTextureId {
    textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            format,
            acacia_rhi::TextureUsages::STORAGE_BINDING | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        ),
    )
}

impl StorageDispatch {
    /// Records the kernel into a compute pass with `writes` as the pass's
    /// named texture writes, and submits the pass.
    fn record_in_graph(
        &mut self,
        writes: &[(&str, acacia_rhi::TextureFormat)],
        runtime_render_textures: bool,
    ) -> Result<(), ComputeDispatchError> {
        let ids: Vec<_> = writes
            .iter()
            .map(|&(_, format)| graph_texture(&self.gpu, &mut self.texture_store, format))
            .collect();
        let storage_textures: Vec<_> = writes
            .iter()
            .zip(&ids)
            .map(|(&(name, format), &id)| (name.to_string(), self.texture_store.view(id).unwrap(), format))
            .collect();
        let overrides = GraphComputeOverrides {
            buffers: &[],
            textures: &[],
            storage_textures: &storage_textures,
            floats: &[],
            vectors: &[],
            matrices: &[],
        };
        let mut encoder = self
            .gpu
            .create_command_encoder(&crate::api::CommandEncoderDescriptor::default());
        let result = {
            let mut pass = encoder.begin_compute_pass(&crate::api::ComputePassDescriptor {
                label: Some("graph storage textures"),
                timestamp_writes: None,
            });
            record_compute_dispatch_into_pass(
                &mut pass,
                &self.gpu,
                &self.modules,
                &self.shaders,
                None,
                &self.buffer_store,
                &self.texture_store,
                None,
                runtime_render_textures.then_some(&self.runtime_render_textures),
                self.shader,
                self.shaders.kernel(self.shader, "main").unwrap(),
                [2, 3, 1],
                &overrides,
            )
        };
        self.gpu.submit(encoder.finish()).unwrap();
        result
    }
}

#[test]
fn graph_dispatch_binds_each_storage_texture_to_the_write_of_its_name() {
    let mut fixture = StorageDispatch::new(&[0, 1]);
    let writes = [
        ("mask", acacia_rhi::TextureFormat::R32Float),
        ("image", acacia_rhi::TextureFormat::Rgba16Float),
    ];
    fixture.record_in_graph(&writes, false).unwrap();
    assert_eq!(fixture.dispatched_groups(), [[2, 3, 1]]);
}

#[test]
fn graph_dispatch_binds_no_write_to_a_storage_texture_of_another_name() {
    let mut fixture = StorageDispatch::new(&[0]);
    let writes = [("history", acacia_rhi::TextureFormat::Rgba16Float)];
    assert_image_error(fixture.record_in_graph(&writes, true), missing);
    assert!(fixture.dispatched_groups().is_empty());
}

#[test]
fn graph_dispatch_refuses_a_write_of_another_format() {
    let mut fixture = StorageDispatch::new(&[0]);
    let writes = [("image", acacia_rhi::TextureFormat::Rgba32Float)];
    assert_image_error(fixture.record_in_graph(&writes, false), rgba32_for_rgba16);
}

#[test]
fn graph_dispatch_binds_the_script_render_texture_where_no_write_has_the_name() {
    let mut fixture = StorageDispatch::new(&[0, 1]);
    let image = fixture.bind("image", crate::TextureFormat::Rgba16Float);
    let writes = [("mask", acacia_rhi::TextureFormat::R32Float)];

    assert_image_error(fixture.record_in_graph(&writes, true), invalid);
    assert_image_error(fixture.record_in_graph(&writes, false), invalid);

    let target = fixture
        .runtime_render_textures
        .ensure_gpu_target(image, &fixture.gpu, &mut fixture.texture_store)
        .unwrap();
    assert_eq!(target.format, acacia_rhi::TextureFormat::Rgba16Float);
    assert_image_error(fixture.record_in_graph(&writes, false), invalid);
    fixture.record_in_graph(&writes, true).unwrap();
    assert_eq!(fixture.dispatched_groups(), [[2, 3, 1]]);
}

#[test]
fn graph_dispatch_refuses_a_script_render_texture_it_cannot_store_to() {
    let mut fixture = StorageDispatch::new(&[0]);
    let texture = fixture
        .runtime_render_textures
        .create(4, 4, crate::TextureFormat::Rgba32Float)
        .unwrap();
    fixture.bind_unchecked("image", texture);
    fixture
        .runtime_render_textures
        .ensure_gpu_target(texture, &fixture.gpu, &mut fixture.texture_store)
        .unwrap();
    assert_image_error(fixture.record_in_graph(&[], true), rgba32_for_rgba16);

    let multisampled_texture = fixture.bind("image", crate::TextureFormat::Rgba16Float);
    let entry = fixture.runtime_render_textures.get_mut(multisampled_texture).unwrap();
    crate::engine::RuntimeRenderTextureState::of_mut(entry).sample_count = 4;
    assert_image_error(fixture.record_in_graph(&[], true), multisampled);

    let unbound = StorageDispatch::new(&[0]).record_in_graph(&[], true);
    assert_image_error(unbound, missing);
}

#[test]
fn compute_storage_writes_bump_render_texture_revision_on_direct_and_graph_dispatch() {
    let mut direct = StorageDispatch::new(&[0]);
    let direct_tex = direct.bind("image", crate::TextureFormat::Rgba16Float);
    let before_direct = direct.runtime_render_textures.revision(direct_tex).unwrap();
    direct.dispatch().unwrap();
    let after_direct = direct.runtime_render_textures.revision(direct_tex).unwrap();
    assert_eq!(after_direct, before_direct + 1);

    let mut graph = StorageDispatch::new(&[0]);
    let graph_tex = graph.bind("image", crate::TextureFormat::Rgba16Float);
    graph
        .runtime_render_textures
        .ensure_gpu_target(graph_tex, &graph.gpu, &mut graph.texture_store)
        .unwrap();
    let before_graph = graph.runtime_render_textures.revision(graph_tex).unwrap();
    graph.record_in_graph(&[], true).unwrap();
    let after_graph = graph.runtime_render_textures.revision(graph_tex).unwrap();
    assert_eq!(after_graph, before_graph + 1);
}
