use acacia_app::{App, DefaultPlugins};

#[path = "web/boot_data.rs"]
mod boot_data;
#[path = "web/fetch.rs"]
mod fetch;
#[cfg(feature = "scripting")]
#[path = "web/managed.rs"]
mod managed;

#[cfg(feature = "acacia-persistence")]
use crate::persistence::configure_persistence;
#[cfg(feature = "scripting")]
use crate::retain_managed_pinvoke_exports;
#[cfg(feature = "scripting")]
use crate::{absorb_unroutable_scripts, install_pending_script_attach_pass, route_pending_scripts};
use crate::{
    asset_data::mount_asset_data_web,
    logging::init_logging,
    plugins,
    project_time::configure_fixed_timestep,
    world_boot::{apply_project_renderer_merge, load_startup_node_bytes},
    RuntimeConfig, RuntimeError,
};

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
    let ptr = unsafe { std::alloc::alloc(layout) };
    if ptr.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    ptr as u32
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn acacia_web_bridge_free(ptr: u32, size: u32, align: u32) {
    if ptr == 0 || size == 0 {
        return;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge free layout");
    };
    unsafe {
        std::alloc::dealloc(ptr as usize as *mut u8, layout);
    }
}

fn web_bridge_layout(size: u32, align: u32) -> Option<std::alloc::Layout> {
    std::alloc::Layout::from_size_align(size as usize, align.max(1) as usize).ok()
}

fn apply_project_name(app: &mut App, config: &RuntimeConfig) {
    if config.project_name.is_empty() {
        return;
    }
    tracing::info!("starting Acacia project '{}'", config.project_name);
    if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
        window.title = config.project_name.clone();
    }
}

fn run_owned_web_boot<T>(
    mut app: App,
    boot: impl FnOnce(&mut App) -> Result<T, RuntimeError>,
) -> Result<(App, T), RuntimeError> {
    match boot(&mut app) {
        Ok(value) => Ok((app, value)),
        Err(boot) => match app.shutdown() {
            Ok(()) => Err(boot),
            Err(shutdown) => Err(RuntimeError::WebBootAndShutdown {
                boot: Box::new(boot),
                shutdown,
            }),
        },
    }
}

#[cfg(not(feature = "scripting"))]
fn reject_script_metadata_without_scripting(has_script_metadata: bool) -> Result<(), RuntimeError> {
    if has_script_metadata {
        return Err(RuntimeError::Web(
            "web script metadata requires the `scripting` feature".to_string(),
        ));
    }
    Ok(())
}

async fn build_web_app(
    config: RuntimeConfig,
    catalog: acacia_loader::BinaryCatalog,
    provider: acacia_loader::PackedMemoryProvider,
    settings: Vec<(acacia_app::SettingsScope, String, acacia_binary::Table)>,
    script_metadata: Option<(Vec<u8>, Vec<u8>)>,
    startup_node: Option<(String, Vec<u8>)>,
    canvas: &web_sys::HtmlCanvasElement,
) -> Result<(App, acacia_gpu::surface::Surface), RuntimeError> {
    #[cfg(feature = "scripting")]
    retain_managed_pinvoke_exports();
    #[cfg(not(feature = "scripting"))]
    reject_script_metadata_without_scripting(script_metadata.is_some())?;
    let target = std::sync::Arc::new(CanvasSurfaceTarget::attach(canvas)?);
    let (gpu, primary_surface) = acacia_gpu::GpuDevice::new_async_with_surface(
        target,
        canvas.width().max(1),
        canvas.height().max(1),
    )
    .await?;
    let (app, ()) = run_owned_web_boot(App::new(), |app| {
        app.add_plugins(DefaultPlugins);
        // `add_2d_render_pipeline` / `add_2d_tail_plugins` only exist under
        // `acacia-rendering2d`; folding the
        // feature check into the flag itself keeps a render2d-off web build (e.g. the
        // stock render3d scaffold) statically on the standard path below regardless
        // of what `is_2d_only()` reports, mirroring the native gate in
        // `plugins::pipeline::add_platform_plugins_for_config`.
        let web_2d_only = cfg!(feature = "acacia-rendering2d") && config.is_2d_only();
        plugins::base::add_platform_plugins_before_gpu(app, &config);
        acacia_gpu::GpuPlugin::insert_device(app, gpu);
        #[cfg(feature = "acacia-compute")]
        if config.has_package("acacia-compute") {
            app.add_plugin(acacia_gpu::GpuComputePlugin);
        }
        if web_2d_only {
            #[cfg(feature = "acacia-rendering2d")]
            {
                plugins::render::add_2d_render_pipeline(app);
                plugins::render::add_post_plugins(app, &config);
            }
        } else {
            plugins::render::add_platform_plugins_after_gpu(app, &config);
        }
        plugins::packages::apply_runtime_config(app, &config);
        if web_2d_only {
            #[cfg(feature = "acacia-rendering2d")]
            plugins::tail::add_2d_tail_plugins(app, &config);
        }
        apply_project_name(app, &config);
        #[cfg(feature = "acacia-persistence")]
        configure_persistence(app, &config).map_err(RuntimeError::Web)?;
        mount_asset_data_web(app, catalog, provider);
        let settings_report =
            acacia_app::settings::load_scoped_settings_tables(&mut app.world, settings);
        if !settings_report.is_success() {
            return Err(RuntimeError::Web(format!(
                "failed to load project settings: {}",
                settings_report.summary()
            )));
        }
        configure_fixed_timestep(app, &config).map_err(RuntimeError::Web)?;

        #[cfg(feature = "scripting")]
        {
            if let Some((field_map, behavior_manifest)) = script_metadata {
                install_web_script_metadata(app, &field_map, &behavior_manifest)?;
            }
            let managed_scripts = init_web_managed_scripts(app)?;
            if managed_scripts {
                acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None)
                    .map_err(RuntimeError::Web)?;
            }
        }
        // Merge the project's build-compiled camera renderer onto the
        // plugin-assembled pipeline before loading the startup node, the same
        // additive merge the native players run. Previously the web boot decoded
        // the baked payload and dropped it; the wasm player now honors it. The
        // web module only compiles with `acacia-rendering`, so the merge fn is
        // always present here.
        apply_project_renderer_merge(&mut app.world, &config).map_err(RuntimeError::Web)?;
        if let Some((path, bytes)) = startup_node {
            load_startup_node_bytes(app, &path, &bytes)?;
            tracing::info!("loaded startup node {path}");
        } else {
            tracing::info!("no startup node configured; starting with an empty world");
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
            .map_err(|_| {
                RuntimeError::Web("failed to tag the canvas for surface creation".to_string())
            })?;
        Ok(Self { raw_handle_id })
    }
}

impl raw_window_handle::HasDisplayHandle for CanvasSurfaceTarget {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::web())
    }
}

impl raw_window_handle::HasWindowHandle for CanvasSurfaceTarget {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let raw = raw_window_handle::RawWindowHandle::Web(raw_window_handle::WebWindowHandle::new(
            self.raw_handle_id,
        ));
        // SAFETY: the handle carries no pointer, only the id the DOM attribute
        // resolves; it stays valid for any lifetime.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
    }
}

fn canvas_by_id(id: &str) -> Result<web_sys::HtmlCanvasElement, RuntimeError> {
    use wasm_bindgen::JsCast;

    if id.trim_ascii().is_empty() {
        return Err(RuntimeError::Web("canvas id is empty".to_string()));
    }
    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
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
        )
        .await?;
        acacia_winit::run_web(app, canvas, primary_surface)?;
        Ok::<(), RuntimeError>(())
    }
    .await;
    result.map_err(runtime_error_to_js)
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use acacia_ecs::Resource;

    use super::*;

    struct DropProbe(Arc<AtomicUsize>);

    impl Resource for DropProbe {}

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn app_with_shutdown_probe(
        shutdowns: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
        failure: Option<&'static str>,
    ) -> App {
        let mut app = App::new();
        app.add_resource(DropProbe(drops));
        app.add_shutdown_hook("web-boot-test", move |_| {
            shutdowns.fetch_add(1, Ordering::SeqCst);
            match failure {
                Some(error) => Err(error.to_string()),
                None => Ok(()),
            }
        });
        app
    }

    #[test]
    fn successful_web_boot_transfers_app_ownership_without_shutdown() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let app = app_with_shutdown_probe(shutdowns.clone(), drops.clone(), None);

        let (mut app, value) = run_owned_web_boot(app, |_| Ok(42_u32)).unwrap();

        assert_eq!(value, 42);
        assert_eq!(shutdowns.load(Ordering::SeqCst), 0);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        app.shutdown().expect("transferred App shutdown");
        drop(app);
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_web_boot_shuts_down_and_drops_the_app() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let app = app_with_shutdown_probe(shutdowns.clone(), drops.clone(), None);

        let error = match run_owned_web_boot::<()>(app, |_| {
            Err(RuntimeError::Web("injected web boot failure".to_string()))
        }) {
            Ok(_) => panic!("web boot unexpectedly succeeded"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            RuntimeError::Web(message) if message == "injected web boot failure"
        ));
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_web_boot_combines_boot_and_shutdown_failures() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let app = app_with_shutdown_probe(
            shutdowns.clone(),
            drops.clone(),
            Some("injected web shutdown failure"),
        );

        let error = match run_owned_web_boot::<()>(app, |_| {
            Err(RuntimeError::Web("injected web boot failure".to_string()))
        }) {
            Ok(_) => panic!("web boot unexpectedly succeeded"),
            Err(error) => error,
        };

        match error {
            RuntimeError::WebBootAndShutdown { boot, shutdown } => {
                assert_eq!(boot.to_string(), "injected web boot failure");
                assert!(shutdown
                    .to_string()
                    .contains("injected web shutdown failure"));
            }
            other => panic!("expected combined web boot/shutdown failure, got {other}"),
        }
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[cfg(not(feature = "scripting"))]
    #[test]
    fn scripting_off_web_boot_rejects_script_metadata() {
        assert!(reject_script_metadata_without_scripting(false).is_ok());
        assert!(matches!(
            reject_script_metadata_without_scripting(true),
            Err(RuntimeError::Web(message))
                if message == "web script metadata requires the `scripting` feature"
        ));
    }

    #[test]
    fn a_canvas_id_of_only_a_non_ascii_space_is_not_empty() {
        // Only ASCII whitespace blanks an id; a no-break space is looked up
        // verbatim and fails later, against the DOM.
        let error = match canvas_by_id("\u{a0}") {
            Ok(_) => panic!("a no-break space must not resolve to a canvas"),
            Err(error) => error,
        };
        assert!(!error.to_string().contains("canvas id is empty"));

        assert!(matches!(
            canvas_by_id(" "),
            Err(RuntimeError::Web(message)) if message == "canvas id is empty"
        ));
    }
}
