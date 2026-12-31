use std::sync::Arc;

use acacia_app::App;
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::FrameDemand;
#[cfg(target_arch = "wasm32")]
use acacia_gpu::surface::Surface;
use acacia_input_core::cursor::CursorState;
use acacia_input_core::provider::PendingInputProviders;
use winit::event_loop::EventLoop;
#[cfg(target_os = "android")]
use winit::platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp};
#[cfg(target_arch = "wasm32")]
use winit::platform::web::EventLoopExtWebSys;

use super::input::{SharedInputQueue, WinitInputProvider, WinitInputQueue};
#[cfg(target_os = "ios")]
use super::ios_scene;
#[cfg(any(
    target_os = "macos",
    all(target_os = "linux", any(feature = "x11", feature = "wayland"))
))]
use super::key_labels;
#[cfg(target_os = "macos")]
use super::open_files;
#[cfg(target_os = "linux")]
use super::pointer_conventions;
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "ios"), test)))]
use super::requested_exit_code;
use super::{AcaciaApp, AcaciaEvent, AppOwner, WinitError};

pub(super) fn finish_event_loop_run(
    app: &mut AppOwner,
    event_loop_result: Result<(), winit::error::EventLoopError>,
) -> Result<(), WinitError> {
    let shutdown_failure = app.observe_shutdown_failure();

    match (event_loop_result, shutdown_failure) {
        (Ok(()), None) => Ok(()),
        (Ok(()), Some(shutdown)) => Err(WinitError::Shutdown(shutdown)),
        (Err(event_loop), None) => Err(WinitError::EventLoop(event_loop)),
        (Err(event_loop), Some(shutdown)) => Err(WinitError::EventLoopAndShutdown { event_loop, shutdown }),
    }
}

/// Runs the winit event loop. Takes ownership of the App.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run(app: App) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    #[cfg(not(target_os = "ios"))]
    if requested_exit_code(&app).is_some() {
        return finish_event_loop_run(&mut app, Ok(()));
    }
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop(app, event_loop, |_| {})
}

#[cfg(target_arch = "wasm32")]
pub fn run_web(app: App, canvas: web_sys::HtmlCanvasElement, primary_surface: Surface) -> Result<(), WinitError> {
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
    let activity = android_app.clone();
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event()
        .with_android_app(android_app)
        .build()
    {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop(app, event_loop, move |host| host.connect_android(&activity))
}

pub(super) fn prepare_app(app: &mut App) -> (SharedInputQueue, bool) {
    let input_queue = Arc::new(std::sync::Mutex::new(WinitInputQueue::default()));

    let input_enabled = if let Some(mut pending) = app.world.get_resource_mut::<PendingInputProviders>() {
        // Add — don't replace — so the gamepad provider that `InputPlugin`
        // registered (gilrs, on by default) survives. `set_provider` clears the
        // whole registry, which silently dropped controller support.
        pending.0.push(Box::new(WinitInputProvider::new(input_queue.clone())));
        true
    } else {
        false
    };

    if app.world.get_resource::<CursorState>().is_none() {
        app.add_resource(CursorState::new());
    }
    app.schedule.initialize(&mut app.world);

    (input_queue, input_enabled)
}

/// `connect` gives the new host what only its caller holds, before the loop
/// runs: Android's activity.
#[cfg(not(target_arch = "wasm32"))]
fn run_with_event_loop(
    mut app: AppOwner,
    event_loop: EventLoop<AcaciaEvent>,
    connect: impl FnOnce(&mut AcaciaApp),
) -> Result<(), WinitError> {
    let (input_queue, input_enabled) = prepare_app(&mut app);
    #[cfg(target_os = "macos")]
    if input_enabled {
        key_labels::macos::watch(&input_queue);
    }
    #[cfg(target_os = "android")]
    if input_enabled {
        let sensors = super::platform_devices::android_sensors::AndroidMotionSensors::new();
        if sensors.has_any_sensor() {
            input_queue
                .lock()
                .expect("input queue lock poisoned")
                .install_motion_sensors(Box::new(sensors));
        }
    }
    #[cfg(target_os = "ios")]
    if input_enabled {
        let sensors = super::platform_devices::ios_sensors::IosMotionSensors::new();
        if sensors.is_available() {
            input_queue
                .lock()
                .expect("input queue lock poisoned")
                .install_motion_sensors(Box::new(sensors));
        }
    }
    let event_proxy = event_loop.create_proxy();
    #[cfg(target_os = "ios")]
    ios_scene::register(event_proxy.clone());
    #[cfg(target_os = "macos")]
    let _open_documents_guard = open_files::OpenDocumentsGuard::install(event_proxy.clone());
    let demand = app.world.resource::<FrameDemand>().clone();
    let wake_proxy = event_proxy.clone();
    demand.set_waker(move || {
        let _ = wake_proxy.send_event(AcaciaEvent::Redraw);
    });
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let mut acacia_app = AcaciaApp::new(app, input_queue, input_enabled, event_proxy);
    connect(&mut acacia_app);
    #[cfg(all(target_os = "linux", any(feature = "x11", feature = "wayland")))]
    if input_enabled {
        acacia_app.key_labels = key_labels::linux::LinuxKeyLabels::watch(&event_loop, &acacia_app.input_queue);
    }
    #[cfg(target_os = "linux")]
    {
        acacia_app.pointer_conventions =
            pointer_conventions::PointerConventions::watch(&event_loop, acacia_app.event_proxy());
    }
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
    let web_motion_sensors = if input_enabled && super::platform_devices::web_sensors::browser_has_motion_sensors() {
        let needs_prompt = super::platform_devices::web_sensors::browser_needs_permission_prompt();
        let (backend, shared) = super::platform_devices::web_sensors::WebMotionSensorBackend::new(event_proxy.clone());
        input_queue
            .lock()
            .expect("input queue lock poisoned")
            .install_motion_sensors(Box::new(backend));
        Some(super::platform_devices::web_sensors::WebMotionSensors::new(
            input_queue.clone(),
            shared,
            event_proxy.clone(),
            needs_prompt,
        ))
    } else {
        None
    };
    // Animation frames pace a visible page and `about_to_wait` times a hidden
    // page's update-only frames. Chrome wakes a hidden page's main-thread
    // timers at most once a second, while a worker's timers are not throttled.
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
    event_loop.set_wait_until_strategy(winit::platform::web::WaitUntilStrategy::Worker);

    let mut acacia_app =
        AcaciaApp::new_with_canvas(app, input_queue, input_enabled, canvas, primary_surface, event_proxy);
    acacia_app.web_motion_sensors = web_motion_sensors;
    event_loop.spawn_app(acacia_app);
    Ok(())
}
