fn finish_event_loop_run(
    app: &mut AppOwner,
    event_loop_result: Result<(), winit::error::EventLoopError>,
) -> Result<(), WinitError> {
    let shutdown_failure = app.observe_shutdown_failure();

    match (event_loop_result, shutdown_failure) {
        (Ok(()), None) => Ok(()),
        (Ok(()), Some(shutdown)) => Err(WinitError::Shutdown(shutdown)),
        (Err(event_loop), None) => Err(WinitError::EventLoop(event_loop)),
        (Err(event_loop), Some(shutdown)) => Err(WinitError::EventLoopAndShutdown {
            event_loop,
            shutdown,
        }),
    }
}

/// Runs the winit event loop. Takes ownership of the App.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(app: App) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop(app, event_loop)
}

#[cfg(target_arch = "wasm32")]
pub fn run_web(
    app: App,
    canvas: web_sys::HtmlCanvasElement,
    primary_surface: Surface,
) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop_and_canvas(app, event_loop, canvas, primary_surface)
}

#[cfg(target_os = "android")]
pub fn run_android(app: App, android_app: AndroidApp) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event()
        .with_android_app(android_app)
        .build()
    {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop(app, event_loop)
}

/// Name of the asset-extraction manifest emitted into the APK `assets/` root by
/// the bundler. Must match `acacia-cli`'s `ANDROID_ASSET_MANIFEST`.
#[cfg(target_os = "android")]
const ANDROID_ASSET_MANIFEST: &str = "acacia_asset_manifest.txt";

/// Extract the APK-bundled assets listed in the generated manifest into the
/// app's internal storage, then point `ACACIA_DATA_DIR` at the extracted
/// `data` directory so the runtime's data discovery and managed-script loading
/// resolve exactly as they do on desktop.
///
/// `AAssetManager` cannot recursively enumerate asset directories, so the
/// bundler writes an explicit file list (`acacia_asset_manifest.txt`) that we
/// replay here. Returns the extracted data directory, or `None` when there is
/// no internal storage path or no manifest (e.g. an assetless project).
#[cfg(target_os = "android")]
pub fn prepare_android_assets(android_app: &AndroidApp) -> Option<std::path::PathBuf> {
    use std::ffi::CString;

    let base = android_app.internal_data_path()?;
    let manager = android_app.asset_manager();

    let manifest_cstr = CString::new(ANDROID_ASSET_MANIFEST).ok()?;
    let manifest = {
        let mut asset = manager.open(&manifest_cstr)?;
        match asset.buffer() {
            Ok(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Err(err) => {
                tracing::error!("failed to read Android asset manifest: {err}");
                return None;
            }
        }
    };

    let mut extracted = 0usize;
    for rel in manifest
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Ok(rel_cstr) = CString::new(rel) else {
            continue;
        };
        let Some(mut asset) = manager.open(&rel_cstr) else {
            tracing::warn!("Android asset listed in manifest but missing from APK: {rel}");
            continue;
        };
        let bytes = match asset.buffer() {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!("failed to read Android asset {rel}: {err}");
                continue;
            }
        };
        let dest = base.join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                tracing::warn!("failed to create directory for Android asset {rel}: {err}");
                continue;
            }
        }
        if let Err(err) = std::fs::write(&dest, bytes) {
            tracing::warn!("failed to write Android asset {rel}: {err}");
            continue;
        }
        extracted += 1;
    }

    tracing::info!(
        "extracted {extracted} Android asset(s) into {}",
        base.display()
    );

    let data_dir = base.join("data");
    std::env::set_var("ACACIA_DATA_DIR", &data_dir);
    Some(data_dir)
}

fn prepare_app(app: &mut App) -> (Arc<Mutex<Vec<RawInputEvent>>>, bool) {
    let input_queue = Arc::new(Mutex::new(Vec::<RawInputEvent>::new()));

    let input_enabled = if let Some(pending) = app.world.get_resource_mut::<PendingInputProviders>()
    {
        // Add — don't replace — so the gamepad provider that `InputPlugin`
        // registered (gilrs, on by default) survives. `set_provider` clears the
        // whole registry, which silently dropped controller support.
        pending
            .0
            .push(Box::new(WinitInputProvider::new(input_queue.clone())));
        true
    } else {
        false
    };

    if app.world.get_resource::<CursorState>().is_none() {
        app.add_resource(CursorState::new());
    }
    let config = app
        .world
        .get_resource::<PlayerConfig>()
        .map(|config| config.clone())
        .unwrap_or_default();
    let frame_demand = app
        .world
        .get_resource::<FrameDemand>()
        .map(|demand| demand.clone());
    if let Some(demand) = frame_demand {
        demand.set_update_mode(config.frame_update_mode);
        demand.set_render_mode(config.frame_render_mode);
    } else {
        app.add_resource(FrameDemand::new(
            config.frame_update_mode,
            config.frame_render_mode,
        ));
    }

    app.schedule.initialize(&mut app.world);

    (input_queue, input_enabled)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_with_event_loop(
    mut app: AppOwner,
    event_loop: EventLoop<AcaciaEvent>,
) -> Result<(), WinitError> {
    let (input_queue, input_enabled) = prepare_app(&mut app);
    let event_proxy = event_loop.create_proxy();
    if let Some(demand) = app.world.get_resource::<FrameDemand>() {
        let wake_proxy = event_proxy.clone();
        demand.set_waker(move || {
            let _ = wake_proxy.send_event(AcaciaEvent::Redraw);
        });
    }
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let mut acacia_app = AcaciaApp::new(app, input_queue, input_enabled, event_proxy);
    let event_loop_result = event_loop.run_app(&mut acacia_app);
    finish_event_loop_run(&mut acacia_app.app, event_loop_result)
}

#[cfg(target_arch = "wasm32")]
fn run_with_event_loop_and_canvas(
    mut app: AppOwner,
    event_loop: EventLoop<AcaciaEvent>,
    canvas: web_sys::HtmlCanvasElement,
    primary_surface: Surface,
) -> Result<(), WinitError> {
    let (input_queue, input_enabled) = prepare_app(&mut app);
    let event_proxy = event_loop.create_proxy();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);

    let acacia_app = AcaciaApp::new_with_canvas(
        app,
        input_queue,
        input_enabled,
        canvas,
        primary_surface,
        event_proxy,
    );
    event_loop.spawn_app(acacia_app);
    Ok(())
}
