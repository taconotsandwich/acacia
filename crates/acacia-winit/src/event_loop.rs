use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_app::{App, CursorLockMode, FullscreenMode, PlayerConfig, Time};
use acacia_ecs::FixedTimestep;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::Surface;
use acacia_gpu::{Extent3d, TextureStore};
use acacia_input::control_path::DeviceId;
use acacia_input::cursor::{CursorLockMode as InputCursorLockMode, CursorState};
use acacia_input::plugin::InputResource;
use acacia_input::provider::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};
use acacia_input::types::{ActionValue, ControlBindingKind};
use acacia_render::{FrameTarget, FrameTargetKind};
use acacia_window::{WindowCommand, WindowCommands, WindowState};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
#[cfg(target_os = "android")]
use winit::platform::android::{activity::AndroidApp, EventLoopBuilderExtAndroid};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

#[derive(Debug, thiserror::Error)]
pub enum WinitError {
    #[error("failed to create event loop: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("failed to create window: {0}")]
    OsError(#[from] winit::error::OsError),
    #[error("GPU error: {0}")]
    Gpu(#[from] acacia_gpu::GpuError),
}

/// An InputProvider backed by a shared queue that the winit event loop pushes into.
pub struct WinitInputProvider {
    queue: Arc<Mutex<Vec<RawInputEvent>>>,
    devices: Vec<DeviceInfo>,
}

impl WinitInputProvider {
    fn new(queue: Arc<Mutex<Vec<RawInputEvent>>>) -> Self {
        let devices = vec![
            DeviceInfo {
                id: DeviceId(0),
                device_type: "Keyboard",
                name: "Keyboard".to_string(),
                controls: keyboard_controls(),
            },
            DeviceInfo {
                id: DeviceId(1),
                device_type: "Mouse",
                name: "Mouse".to_string(),
                controls: vec![
                    ControlInfo::new("LeftButton", ControlBindingKind::Button),
                    ControlInfo::new("RightButton", ControlBindingKind::Button),
                    ControlInfo::new("MiddleButton", ControlBindingKind::Button),
                    ControlInfo::typed(
                        "Position",
                        ControlBindingKind::None,
                        acacia_input::ActionValueType::Vector2,
                    ),
                    ControlInfo::new("ScrollWheel", ControlBindingKind::Vector2),
                ],
            },
        ];
        Self { queue, devices }
    }
}

fn keyboard_controls() -> Vec<ControlInfo> {
    const NAMES: &[&str] = &[
        "Space",
        "Enter",
        "Escape",
        "Tab",
        "Backspace",
        "LeftShift",
        "RightShift",
        "LeftCtrl",
        "RightCtrl",
        "LeftAlt",
        "RightAlt",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "L",
        "M",
        "N",
        "O",
        "P",
        "Q",
        "R",
        "S",
        "T",
        "U",
        "V",
        "W",
        "X",
        "Y",
        "Z",
        "Alpha0",
        "Alpha1",
        "Alpha2",
        "Alpha3",
        "Alpha4",
        "Alpha5",
        "Alpha6",
        "Alpha7",
        "Alpha8",
        "Alpha9",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
    ];

    NAMES
        .iter()
        .map(|&name| ControlInfo::new(name, ControlBindingKind::Button))
        .collect()
}

impl InputProvider for WinitInputProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>) {
        let mut queue = self.queue.lock().expect("input queue lock poisoned");
        events.append(&mut queue);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

struct AcaciaApp {
    app: App,
    window: Option<Arc<Window>>,
    surface: Option<Surface<'static>>,
    input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
    frame_start: Instant,
    capture: Option<crate::capture::FrameCapture>,
}

impl AcaciaApp {
    fn new(app: App, input_queue: Arc<Mutex<Vec<RawInputEvent>>>) -> Self {
        Self {
            app,
            window: None,
            surface: None,
            input_queue,
            frame_start: Instant::now(),
            capture: crate::capture::FrameCapture::from_env(),
        }
    }

    fn player_config(&self) -> PlayerConfig {
        self.app
            .world
            .get_resource::<PlayerConfig>()
            .cloned()
            .unwrap_or_default()
    }

    fn target_frame_rate(&self) -> i32 {
        self.app
            .world
            .get_resource::<PlayerConfig>()
            .map(|c| c.target_frame_rate)
            .unwrap_or(0)
    }

    fn push_input(&self, control_path: String, value: ActionValue) {
        let event = RawInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        };
        self.input_queue
            .lock()
            .expect("input queue lock poisoned")
            .push(event);
    }

    fn update_window_state(&mut self, update: impl FnOnce(&mut WindowState)) {
        if let Some(state) = self.app.world.get_resource_mut::<WindowState>() {
            update(state);
        }
    }

    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let window = window.clone();
        let drained: Vec<WindowCommand> = {
            let Some(cmds) = self.app.world.get_resource_mut::<WindowCommands>() else {
                return;
            };
            cmds.queue.drain(..).collect()
        };

        for cmd in drained {
            match cmd {
                WindowCommand::SetTitle(t) => {
                    window.set_title(&t);
                    self.update_window_state(|state| state.title = t);
                }
                WindowCommand::SetSize(width, height) => {
                    let width = width.max(1);
                    let height = height.max(1);
                    let _ = window.request_inner_size(PhysicalSize::new(width, height));
                    self.update_window_state(|state| {
                        state.width = width;
                        state.height = height;
                        state.resized = true;
                    });
                }
                WindowCommand::SetFullscreen(mode) => {
                    let fullscreen = match mode {
                        FullscreenMode::Windowed => None,
                        FullscreenMode::Borderless => {
                            Some(Fullscreen::Borderless(window.current_monitor()))
                        }
                        FullscreenMode::Exclusive => None,
                    };
                    window.set_fullscreen(fullscreen);
                    self.update_window_state(|state| state.fullscreen = mode);
                }
                WindowCommand::SetResizable(resizable) => {
                    window.set_resizable(resizable);
                    self.update_window_state(|state| state.resizable = resizable);
                }
                WindowCommand::SetVsync(vsync) => {
                    if let (Some(gpu), Some(surface)) = (
                        self.app.world.get_resource::<GpuDevice>(),
                        self.surface.as_mut(),
                    ) {
                        surface.set_present_mode(gpu, vsync);
                    }
                    self.update_window_state(|state| state.vsync = vsync);
                }
                WindowCommand::SetCursorVisible(v) => {
                    window.set_cursor_visible(v);
                    self.update_window_state(|state| state.cursor_visible = v);
                }
                WindowCommand::SetCursorGrab(mode) => {
                    let grab = match mode {
                        CursorLockMode::None => CursorGrabMode::None,
                        CursorLockMode::Locked => CursorGrabMode::Locked,
                        CursorLockMode::Confined => CursorGrabMode::Confined,
                    };
                    let _ = window.set_cursor_grab(grab);
                    self.update_window_state(|state| state.cursor_grab = mode);
                }
                WindowCommand::Close => {
                    self.update_window_state(|state| state.close_requested = true);
                    event_loop.exit();
                }
            }
        }
    }

    fn apply_cursor_state(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let window = window.clone();

        let (lock_mode, visible) = {
            let Some(cursor) = self.app.world.get_resource_mut::<CursorState>() else {
                return;
            };
            if !cursor.dirty {
                return;
            }
            cursor.dirty = false;
            (cursor.lock_mode, cursor.visible)
        };

        let grab = match lock_mode {
            InputCursorLockMode::None => CursorGrabMode::None,
            InputCursorLockMode::Locked => CursorGrabMode::Locked,
            InputCursorLockMode::Confined => CursorGrabMode::Confined,
        };
        let _ = window.set_cursor_grab(grab);
        window.set_cursor_visible(visible);

        self.update_window_state(|state| {
            state.cursor_visible = visible;
            state.cursor_grab = match lock_mode {
                InputCursorLockMode::None => CursorLockMode::None,
                InputCursorLockMode::Locked => CursorLockMode::Locked,
                InputCursorLockMode::Confined => CursorLockMode::Confined,
            };
        });
    }
}

impl ApplicationHandler for AcaciaApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let config = self.player_config();

        let fullscreen = match config.fullscreen_mode {
            FullscreenMode::Borderless => Some(Fullscreen::Borderless(None)),
            _ => None,
        };

        let title = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| state.title.clone())
            .unwrap_or_else(|| "Acacia".to_string());

        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(
                config.default_width,
                config.default_height,
            ))
            .with_resizable(config.resizable)
            .with_fullscreen(fullscreen);

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };

        window.set_cursor_visible(config.default_cursor_visible);
        let grab = match config.default_cursor_lock_mode {
            CursorLockMode::None => CursorGrabMode::None,
            CursorLockMode::Locked => CursorGrabMode::Locked,
            CursorLockMode::Confined => CursorGrabMode::Confined,
        };
        let _ = window.set_cursor_grab(grab);

        // Make the new window the key/focused window on launch. Without this,
        // a freshly-created window receives passive mouse-move tracking but no
        // keyboard or click events until the user manually activates it (macOS
        // delivers moved events to the view under the cursor via its tracking
        // area regardless of key status, but routes key/mouse-down events only
        // to the key window). Requesting focus here makes the app controllable
        // immediately after launch.
        window.focus_window();

        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            let size = window.inner_size();
            // Frame capture copies the presented texture back to the CPU, which
            // requires COPY_SRC usage on the surface. Request it only in capture
            // mode so the normal present path keeps its present-only usage.
            let extra_usage = if self.capture.is_some() {
                wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::empty()
            };
            match Surface::new_with_usage(
                gpu,
                window.clone(),
                size.width.max(1),
                size.height.max(1),
                extra_usage,
            ) {
                Ok(surface) => self.surface = Some(surface),
                Err(e) => eprintln!("failed to create surface: {e}"),
            }
        }

        let size = window.inner_size();
        if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
            ws.width = size.width;
            ws.height = size.height;
            ws.scale_factor = window.scale_factor();
            ws.fullscreen = config.fullscreen_mode;
            ws.resizable = config.resizable;
            ws.vsync = config.vsync;
            ws.cursor_visible = config.default_cursor_visible;
            ws.cursor_grab = config.default_cursor_lock_mode;
        }

        self.window = Some(window);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
                    ws.width = size.width;
                    ws.height = size.height;
                    ws.resized = true;
                }
                if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
                    if let Some(surface) = self.surface.as_mut() {
                        surface.resize(gpu, size.width, size.height);
                    }
                }
            }

            WindowEvent::Resized(_) => {}

            WindowEvent::CloseRequested => {
                if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
                    ws.close_requested = true;
                }
                event_loop.exit();
            }

            WindowEvent::Focused(focused) => {
                if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
                    ws.focused = focused;
                }
            }

            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key_code) = event.physical_key {
                    let name = keycode_to_control_name(key_code);
                    if name != "Unknown" {
                        let control_path = format!("Keyboard/{name}");
                        let value = ActionValue::Bool(event.state == ElementState::Pressed);
                        self.push_input(control_path, value);
                    }
                }
            }

            WindowEvent::MouseInput { button, state, .. } => {
                let name = match button {
                    MouseButton::Left => "LeftButton",
                    MouseButton::Right => "RightButton",
                    MouseButton::Middle => "MiddleButton",
                    _ => return,
                };
                let control_path = format!("Mouse/{name}");
                let value = ActionValue::Bool(state == ElementState::Pressed);
                self.push_input(control_path, value);
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.push_input(
                    "Mouse/Position".to_string(),
                    ActionValue::Vector2([position.x as f32, position.y as f32]),
                );
            }

            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
                    winit::event::MouseScrollDelta::PixelDelta(pos) => (pos.x as f32, pos.y as f32),
                };
                self.push_input(
                    "Mouse/ScrollWheel".to_string(),
                    ActionValue::Vector2([dx, dy]),
                );
            }

            WindowEvent::RedrawRequested => {
                let frame_delta = if let Some(time) = self.app.world.get_resource_mut::<Time>() {
                    time.update();
                    Some(time.delta_secs())
                } else {
                    None
                };
                if let (Some(dt), Some(fs)) = (
                    frame_delta,
                    self.app.world.get_resource_mut::<FixedTimestep>(),
                ) {
                    fs.delta_secs = dt;
                }

                if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
                    ws.resized = false;
                }

                self.process_window_commands(event_loop);
                self.apply_cursor_state();

                let acquired_frame = if let Some(surface) = self.surface.as_ref() {
                    match surface.acquire() {
                        Ok(frame) => {
                            let size = self
                                .window
                                .as_ref()
                                .map(|window| window.inner_size())
                                .unwrap_or_default();
                            let width = size.width.max(1);
                            let height = size.height.max(1);
                            if let Some(textures) =
                                self.app.world.get_resource_mut::<TextureStore>()
                            {
                                let texture_handle = textures.import_external(
                                    &frame.texture,
                                    surface.format(),
                                    Extent3d {
                                        width,
                                        height,
                                        depth_or_array_layers: 1,
                                    },
                                    1,
                                );
                                self.app.world.insert_resource(FrameTarget::imported(
                                    FrameTargetKind::Swapchain,
                                    texture_handle,
                                    width,
                                    height,
                                    surface.format(),
                                ));
                                Some((texture_handle, frame))
                            } else {
                                frame.present();
                                None
                            }
                        }
                        Err(err) => {
                            eprintln!("failed to acquire surface frame: {err}");
                            None
                        }
                    }
                } else {
                    None
                };

                self.app.update();

                if let Some((texture_handle, frame)) = acquired_frame {
                    if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
                        let _ = textures.remove_imported(texture_handle);
                    }
                    self.app.world.remove_resource::<FrameTarget>();

                    // Capture the freshly rendered frame before presenting it.
                    let exit_after_capture = match (
                        self.capture.as_mut(),
                        self.app.world.get_resource::<GpuDevice>(),
                    ) {
                        (Some(capture), Some(gpu)) => capture.on_frame(gpu, &frame.texture),
                        _ => false,
                    };

                    frame.present();

                    if exit_after_capture {
                        event_loop.exit();
                    }
                }

                let target_frame_rate = self.target_frame_rate();
                if target_frame_rate > 0 {
                    let target = Duration::from_secs_f64(1.0 / target_frame_rate as f64);
                    let elapsed = self.frame_start.elapsed();
                    if elapsed < target {
                        std::thread::sleep(target - elapsed);
                    }
                }
                self.frame_start = Instant::now();
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

/// Runs the winit event loop. Takes ownership of the App.
pub fn run(app: App) -> Result<(), WinitError> {
    let event_loop = EventLoop::new()?;
    run_with_event_loop(app, event_loop)
}

#[cfg(target_os = "android")]
pub fn run_android(app: App, android_app: AndroidApp) -> Result<(), WinitError> {
    let event_loop = EventLoop::builder().with_android_app(android_app).build()?;
    run_with_event_loop(app, event_loop)
}

fn run_with_event_loop(mut app: App, event_loop: EventLoop<()>) -> Result<(), WinitError> {
    let input_queue = Arc::new(Mutex::new(Vec::<RawInputEvent>::new()));

    if let Some(input) = app.world.get_resource_mut::<InputResource>() {
        input.set_provider(Box::new(WinitInputProvider::new(input_queue.clone())));
    }

    app.schedule.initialize(&mut app.world);

    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);

    let mut acacia_app = AcaciaApp::new(app, input_queue);
    event_loop.run_app(&mut acacia_app)?;
    Ok(())
}

fn keycode_to_control_name(key: KeyCode) -> &'static str {
    match key {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "Alpha0",
        KeyCode::Digit1 => "Alpha1",
        KeyCode::Digit2 => "Alpha2",
        KeyCode::Digit3 => "Alpha3",
        KeyCode::Digit4 => "Alpha4",
        KeyCode::Digit5 => "Alpha5",
        KeyCode::Digit6 => "Alpha6",
        KeyCode::Digit7 => "Alpha7",
        KeyCode::Digit8 => "Alpha8",
        KeyCode::Digit9 => "Alpha9",
        KeyCode::Space => "Space",
        KeyCode::Enter => "Enter",
        KeyCode::Escape => "Escape",
        KeyCode::Backspace => "Backspace",
        KeyCode::Tab => "Tab",
        KeyCode::ShiftLeft => "LeftShift",
        KeyCode::ShiftRight => "RightShift",
        KeyCode::ControlLeft => "LeftCtrl",
        KeyCode::ControlRight => "RightCtrl",
        KeyCode::AltLeft => "LeftAlt",
        KeyCode::AltRight => "RightAlt",
        KeyCode::ArrowUp => "ArrowUp",
        KeyCode::ArrowDown => "ArrowDown",
        KeyCode::ArrowLeft => "ArrowLeft",
        KeyCode::ArrowRight => "ArrowRight",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Delete => "Delete",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "PageUp",
        KeyCode::PageDown => "PageDown",
        KeyCode::Insert => "Insert",
        KeyCode::CapsLock => "CapsLock",
        KeyCode::Comma => "Comma",
        KeyCode::Period => "Period",
        KeyCode::Slash => "Slash",
        KeyCode::Semicolon => "Semicolon",
        KeyCode::Quote => "Quote",
        KeyCode::BracketLeft => "LeftBracket",
        KeyCode::BracketRight => "RightBracket",
        KeyCode::Backslash => "Backslash",
        KeyCode::Minus => "Minus",
        KeyCode::Equal => "Equals",
        KeyCode::Backquote => "BackQuote",
        _ => "Unknown",
    }
}
