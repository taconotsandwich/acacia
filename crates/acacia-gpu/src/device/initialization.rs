use super::*;

impl GpuDevice {
    pub fn new(compatible_surface: Option<SharedSurfaceTarget>) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async(compatible_surface))
    }

    pub async fn new_async(compatible_surface: Option<SharedSurfaceTarget>) -> Result<Self, GpuError> {
        Self::new_async_with_config(compatible_surface, &GraphicsConfig::default()).await
    }

    pub fn new_with_config(config: &GraphicsConfig) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async_with_config(None, config))
    }

    pub async fn new_async_with_config(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
    ) -> Result<Self, GpuError> {
        let backend = BackendProvider::linked(config.backend)?;
        Self::new_async_with_backend(compatible_surface, config, &backend).await
    }

    #[cfg(any(feature = "editor-backend", feature = "test-fixtures", test))]
    pub fn new_with_backend_factory(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
        name: impl Into<String>,
        factory: Arc<dyn RhiBackendFactory>,
    ) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async_with_backend_factory(
            compatible_surface,
            config,
            name,
            factory,
        ))
    }

    #[cfg(any(feature = "editor-backend", feature = "test-fixtures", test))]
    pub async fn new_async_with_backend_factory(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
        name: impl Into<String>,
        factory: Arc<dyn RhiBackendFactory>,
    ) -> Result<Self, GpuError> {
        let backend = BackendProvider::new(name, factory)?;
        Self::new_async_with_backend(compatible_surface, config, &backend).await
    }

    pub(crate) async fn new_async_with_backend(
        compatible_surface: Option<SharedSurfaceTarget>,
        config: &GraphicsConfig,
        backend: &BackendProvider,
    ) -> Result<Self, GpuError> {
        let selected = backend
            .select_and_open(compatible_surface, config.requirements.clone(), config.adapter)
            .await?;
        Ok(Self::from_selected(selected))
    }

    pub async fn new_async_with_surface<T>(target: Arc<T>, width: u32, height: u32) -> Result<(Self, Surface), GpuError>
    where
        T: WindowSurfaceTarget + 'static,
    {
        Self::new_async_with_surface_config(target, width, height, &GraphicsConfig::default()).await
    }

    pub async fn new_async_with_surface_config<T>(
        target: Arc<T>,
        width: u32,
        height: u32,
        config: &GraphicsConfig,
    ) -> Result<(Self, Surface), GpuError>
    where
        T: WindowSurfaceTarget + 'static,
    {
        let target = SharedSurfaceTarget::new(target);
        let gpu = Self::new_async_with_config(Some(target.clone()), config).await?;
        // This surface exists before any project settings load, so it keeps
        // the linear default and presents in the default `On` mode until its
        // window sets another.
        let surface = Surface::from_target(
            &gpu,
            target,
            width,
            height,
            acacia_rhi::TextureUsages::empty(),
            SurfaceAlpha::Opaque,
            acacia_app::ColorSpace::Linear,
            acacia_app::PresentMode::On,
        )?;
        Ok((gpu, surface))
    }

    fn from_selected(selected: SelectedDevice) -> Self {
        Self {
            pipelines: crate::PipelineCache::new(),
            wait_for_pipelines: false,
            raw: selected.opened.device,
            adapter: Arc::new(selected.opened.adapter),
            backend: selected.backend,
            diagnostics: Arc::new(selected.diagnostics),
            latest_submission: Arc::new(Mutex::new(None)),
            completion: Arc::default(),
            device_lost: Arc::new(AtomicBool::new(false)),
            surface_presentations: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}
