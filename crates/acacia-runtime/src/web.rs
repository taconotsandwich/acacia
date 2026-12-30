use acacia_app::{App, DefaultPlugins};

#[path = "web/boot_data.rs"]
mod boot_data;
#[path = "web/fetch.rs"]
mod fetch;
#[cfg(feature = "scripting")]
#[path = "web/managed.rs"]
mod managed;
#[cfg(feature = "project-tests")]
pub(crate) mod testing;

#[cfg(feature = "acacia-persistence")]
use crate::persistence::configure_persistence;
#[cfg(feature = "scripting")]
use crate::retain_managed_pinvoke_exports;
use crate::{
    RuntimeConfig, RuntimeError, asset_data::mount_asset_data_web, launch::page_launch_values, logging::init_logging,
    plugins, project_time::configure_fixed_timestep, world_boot::load_startup_node_bytes,
};
#[cfg(feature = "scripting")]
use crate::{absorb_unroutable_scripts, install_pending_script_attach_pass, route_pending_scripts};

#[cfg(not(feature = "scripting"))]
use crate::web_boot::reject_script_metadata_without_scripting;
use crate::web_boot::{boot_web_app, canvas_id_is_blank};
use boot_data::load_web_boot_data;
#[cfg(feature = "scripting")]
use managed::{init_web_managed_scripts, install_web_script_metadata};

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn acacia_web_bridge_alloc(size: u32, align: u32) -> u32 {
    if size == 0 {
        return 0;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge allocation layout");
    };
    // SAFETY: layout has a nonzero size, since a zero size returned above.
    let ptr = unsafe { std::alloc::alloc(layout) };
    if ptr.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    ptr as u32
}

/// Frees a block that [`acacia_web_bridge_alloc`] returned.
///
/// A zero `ptr` or a zero `size` frees nothing.
///
/// # Safety
///
/// A nonzero `ptr` must be a block that `acacia_web_bridge_alloc(size, align)`
/// returned with these same `size` and `align` values and that has not been
/// freed since.
#[wasm_bindgen::prelude::wasm_bindgen]
pub unsafe fn acacia_web_bridge_free(ptr: u32, size: u32, align: u32) {
    if ptr == 0 || size == 0 {
        return;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge free layout");
    };
    // SAFETY: the caller promises ptr came from acacia_web_bridge_alloc with
    // this same size and align, so layout is the one it was allocated with.
    unsafe {
        std::alloc::dealloc(ptr as usize as *mut u8, layout);
    }
}

fn web_bridge_layout(size: u32, align: u32) -> Option<std::alloc::Layout> {
    std::alloc::Layout::from_size_align(size as usize, align.max(1) as usize).ok()
}

#[allow(clippy::too_many_arguments)]
async fn build_web_app(
    config: RuntimeConfig,
    catalog: acacia_loader::BinaryCatalog,
    provider: acacia_loader::PackedMemoryProvider,
    settings: Vec<acacia_app::SettingsEntry>,
    script_metadata: Option<(Vec<u8>, Vec<u8>)>,
    startup_node: Option<(String, Vec<u8>)>,
    canvas: &web_sys::HtmlCanvasElement,
    #[cfg(feature = "project-tests")] test_boot: Option<testing::WebTestBoot<'_>>,
) -> Result<(App, acacia_gpu::surface::Surface), RuntimeError> {
    let player = crate::player_composition::PlayerComposition { config };
    let config = &player.config;
    #[cfg(feature = "scripting")]
    retain_managed_pinvoke_exports();
    #[cfg(not(feature = "scripting"))]
    reject_script_metadata_without_scripting(script_metadata.is_some())?;
    let target = std::sync::Arc::new(CanvasSurfaceTarget::attach(canvas)?);
    let (gpu, primary_surface) = acacia_gpu::GpuDevice::new_async_with_surface_config(
        target,
        canvas.width().max(1),
        canvas.height().max(1),
        &config.graphics.to_gpu_config(),
    )
    .await?;
    // A test host reads the published values from the world.
    #[cfg(feature = "project-tests")]
    let prints_published = test_boot.is_none();
    #[cfg(not(feature = "project-tests"))]
    let prints_published = true;
    let values = page_launch_values(&page_address()?);
    let (app, ()) = boot_web_app(&config.launch, values, prints_published, |app| {
        app.add_plugins(DefaultPlugins);
        // `add_2d_tail_plugins` only exist under
        // `acacia-rendering2d`; folding the
        // feature check into the flag itself keeps a render2d-off web build (e.g. the
        // stock render3d scaffold) statically on the standard path below regardless
        // of what `is_2d_only()` reports, mirroring the native gate in
        // `plugins::pipeline::add_platform_plugins_for_config`.
        let web_2d_only = cfg!(feature = "acacia-rendering2d") && config.is_2d_only();
        plugins::base::add_platform_plugins_before_gpu(app, config);
        crate::graphics::install(app, config).map_err(RuntimeError::Web)?;
        crate::graphics::log_active_backend(&gpu);
        acacia_gpu::GpuPlugin::insert_device(app, gpu);
        #[cfg(feature = "acacia-compute")]
        if config.has_package("acacia-compute") {
            app.add_plugin(acacia_gpu::GpuComputePlugin);
            #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
            {
                crate::compute_bridge::install_render_graph_compute_bridge(&mut app.world);
                crate::compute_bridge::install_compute_texture_resolve_system(app);
            }
        }
        if web_2d_only {
            #[cfg(feature = "acacia-rendering2d")]
            {
                plugins::render::add_post_plugins(app, config);
                plugins::packages::apply_runtime_config(app, config);
                plugins::tail::add_2d_tail_plugins(app, config);
            }
        } else {
            plugins::render::add_platform_plugins_after_gpu(app, config);
        }
        acacia_engine_identity::report_runtime(&config.engine_identity);
        if !config.project_name.is_empty() {
            tracing::info!("starting Acacia project '{}'", config.project_name);
        }
        #[cfg(feature = "acacia-persistence")]
        configure_persistence(
            app,
            config,
            #[cfg(feature = "project-tests")]
            test_boot.as_ref().map(|boot| boot.options.user_root.as_path()),
        )
        .map_err(|err| RuntimeError::Web(format!("failed to configure persistence: {err}")))?;
        mount_asset_data_web(app, catalog, provider);
        let settings_report = acacia_app::settings::load_scoped_settings_entries(
            &mut app.world,
            settings.clone(),
            acacia_app::UnownedProjectSettings::Defer,
        );
        if !settings_report.is_success() {
            return Err(RuntimeError::Web(format!(
                "failed to load project settings: {}",
                settings_report.summary()
            )));
        }
        crate::apply_window_settings(&mut app.world, &config.project_name);
        configure_fixed_timestep(app, &config.engine_packages).map_err(|error| RuntimeError::Web(error.to_string()))?;
        plugins::base::start_audio_output(app, config);

        #[cfg(feature = "scripting")]
        let managed_scripts = {
            if let Some((field_map, behavior_manifest)) = script_metadata {
                install_web_script_metadata(app, &field_map, &behavior_manifest)?;
            }
            let managed_scripts = init_web_managed_scripts(app)?;
            if managed_scripts {
                acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None)
                    .map_err(|error| RuntimeError::Web(error.to_string()))?;
            }
            managed_scripts
        };
        let script_settings_report = crate::finalize_runtime_project_settings(&mut app.world);
        if !script_settings_report.is_success() {
            return Err(RuntimeError::Web(format!(
                "failed to load project settings: {}",
                script_settings_report.summary()
            )));
        }
        #[cfg(feature = "scripting")]
        if managed_scripts {
            acacia_script_cs::ffi::data_asset::pre_cache_settings_entries(&mut app.world, &settings, &[])
                .map_err(|error| RuntimeError::Web(error.to_string()))?;
        }
        // The camera renderers assemble before the startup node, as on the
        // native players.
        player
            .apply_renderers(app)
            .map_err(|error| RuntimeError::Web(error.to_string()))?;
        if let Some((path, bytes)) = startup_node {
            load_startup_node_bytes(app, &path, &bytes)?;
            tracing::info!("loaded startup node {path}");
        } else {
            tracing::info!("no startup node configured; starting with an empty world");
        }

        #[cfg(feature = "project-tests")]
        if let Some(boot) = test_boot {
            let info = crate::AppBootInfo {
                data_dir: boot.data_dir,
                startup_world: config.startup_world.clone(),
                startup_node_bin: config.startup_node_bin.clone(),
                engine_identity: config.engine_identity.clone(),
                engine_packages: config.engine_packages.clone(),
            };
            (boot.prepare)(app, &info).map_err(RuntimeError::Prepare)?;
            if boot.options.mode == crate::TestAppMode::Discover {
                return Ok(());
            }
        }

        #[cfg(feature = "scripting")]
        {
            // Same D6 policy as the native players: unroutable authored scripts
            // warn once and are skipped, integrity failures fail the boot.
            let routing = route_pending_scripts(&mut app.world);
            absorb_unroutable_scripts(&mut app.world, routing).map_err(RuntimeError::Web)?;
            acacia_script_cs::reconcile_managed_lifecycle_graph(app);
            install_pending_script_attach_pass(app);
        }
        #[cfg(feature = "remote-inspection")]
        crate::inspect_remote::install_from_boot(app).map_err(RuntimeError::Web)?;
        Ok(())
    })?;
    Ok((app, primary_surface))
}

/// Surface target that names the canvas by its `data-raw-handle` attribute,
/// the raw-window-handle web convention the wgpu backend resolves through the
/// DOM. Holding only the id keeps the target plain data, so the RHI's
/// `Send + Sync` target bound needs no unsafe claim about JS values.
struct CanvasSurfaceTarget {
    raw_handle_id: u32,
}

impl CanvasSurfaceTarget {
    fn attach(canvas: &web_sys::HtmlCanvasElement) -> Result<Self, RuntimeError> {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_RAW_HANDLE_ID: AtomicU32 = AtomicU32::new(1);
        let raw_handle_id = NEXT_RAW_HANDLE_ID.fetch_add(1, Ordering::Relaxed);
        canvas
            .set_attribute("data-raw-handle", &raw_handle_id.to_string())
            .map_err(|_| RuntimeError::Web("failed to tag the canvas for surface creation".to_string()))?;
        Ok(Self { raw_handle_id })
    }
}

impl raw_window_handle::HasDisplayHandle for CanvasSurfaceTarget {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::web())
    }
}

impl raw_window_handle::HasWindowHandle for CanvasSurfaceTarget {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let raw = raw_window_handle::RawWindowHandle::Web(raw_window_handle::WebWindowHandle::new(self.raw_handle_id));
        // SAFETY: the handle carries no pointer, only the id the DOM attribute
        // resolves; it stays valid for any lifetime.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
    }
}

fn page_address() -> Result<String, RuntimeError> {
    let window = web_sys::window().ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    window
        .location()
        .href()
        .map_err(|_| RuntimeError::Web("the page address is unavailable".to_string()))
}

fn canvas_by_id(id: &str) -> Result<web_sys::HtmlCanvasElement, RuntimeError> {
    use wasm_bindgen::JsCast;

    if canvas_id_is_blank(id) {
        return Err(RuntimeError::Web("canvas id is empty".to_string()));
    }
    let window = web_sys::window().ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let document = window
        .document()
        .ok_or_else(|| RuntimeError::Web("browser document is unavailable".to_string()))?;
    let element = document
        .get_element_by_id(id)
        .ok_or_else(|| RuntimeError::Web(format!("canvas element '{id}' was not found")))?;
    element
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| RuntimeError::Web(format!("element '{id}' is not a canvas")))
}

fn runtime_error_to_js(err: RuntimeError) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(&err.to_string())
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn acacia_runtime_run_web(
    canvas_id: String,
    data_base_url: String,
    scripts_base_url: String,
) -> Result<(), wasm_bindgen::JsValue> {
    init_logging();
    let result = async {
        let canvas = canvas_by_id(&canvas_id)?;
        let (config, catalog, provider, settings, script_metadata, startup_node) =
            load_web_boot_data(&data_base_url, &scripts_base_url).await?;
        let (app, primary_surface) = build_web_app(
            config,
            catalog,
            provider,
            settings,
            script_metadata,
            startup_node,
            &canvas,
            #[cfg(feature = "project-tests")]
            None,
        )
        .await?;
        acacia_winit::run_web(app, canvas, primary_surface)?;
        Ok::<(), RuntimeError>(())
    }
    .await;
    result.map_err(runtime_error_to_js)
}
