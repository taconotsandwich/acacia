use acacia_app::App;

use crate::RuntimeConfig;

#[cfg(any(
    all(feature = "acacia-audio", not(feature = "server")),
    feature = "internal-particles",
    all(feature = "acacia-video", not(feature = "server"))
))]
pub(super) fn add_media_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-audio", not(feature = "server")))]
    if config.has_package("acacia-audio") {
        app.add_plugin(acacia_audio::AudioPlugin::without_output());
    }
    #[cfg(all(feature = "acacia-audio", feature = "acacia-input", not(feature = "server")))]
    add_haptic_system(app, config);
    // `VfxPlugin` needs only the `AssetServer` (for effect resolution, set up
    // by `AssetLoaderPlugin`) and registers the particle system component
    // descriptors before the startup world loads. Render wiring lives in a
    // separate `VfxRenderPlugin` that runs after the geometry render plugins.
    #[cfg(feature = "internal-particles")]
    if config.has_particles() {
        #[cfg(feature = "acacia-particles3d")]
        if config.has_package("acacia-particles3d") {
            app.add_plugin(acacia_particles3d::ParticlePlugin3D);
        }
        #[cfg(feature = "acacia-particles2d")]
        if config.has_package("acacia-particles2d") {
            app.add_plugin(acacia_particles2d::ParticlePlugin2D);
        }
    }
    // `VideoPlugin` registers the `VideoClip` loader, playback state, and UI
    // video systems before the startup scene begins updating.
    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    if config.has_package("acacia-video") {
        app.add_plugin(acacia_video::VideoPlugin);
    }
}

#[cfg(not(any(
    all(feature = "acacia-audio", not(feature = "server")),
    feature = "internal-particles",
    all(feature = "acacia-video", not(feature = "server"))
)))]
pub(super) fn add_media_plugins(_app: &mut App, _config: &RuntimeConfig) {}

/// Offers the platform decoder ahead of the software decoder. Vulkan
/// requires the renderer's device. VideoToolbox opens its own session.
///
/// The installed list is process-wide, so the first eligible app installs
/// it and every later app in the process plays through the same list. The
/// once-guard keeps those later apps from installing again; an install that
/// still fails, because another host installed first or a clip opened before
/// the device came up, leaves playback on the software decoder and says why.
/// A device that cannot decode AV1 is declined clip by clip, so playback on it
/// falls through to the software decoder as well.
#[cfg(all(
    feature = "acacia-video",
    feature = "acacia-rendering",
    not(feature = "server"),
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub(crate) fn install_video_backends(app: &App, config: &RuntimeConfig) {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    install_video_backends_once(&INSTALL, config, || {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        let backend = {
            let device = app.world.get_resource::<acacia_gpu::GpuDevice>()?;
            std::sync::Arc::new(acacia_video_vulkan::VulkanBackend::new(&device))
        };
        #[cfg(target_os = "macos")]
        let backend = {
            let device = app.world.get_resource::<acacia_gpu::GpuDevice>();
            acacia_video_videotoolbox::backend(device.as_deref())?
        };
        Some(vec![backend])
    });
}

#[cfg(all(
    feature = "acacia-video",
    feature = "acacia-rendering",
    not(feature = "server"),
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub(crate) fn install_video_backends_once(
    once: &std::sync::Once,
    config: &RuntimeConfig,
    backends: impl FnOnce() -> Option<Vec<std::sync::Arc<dyn acacia_video::DecodeBackend>>>,
) {
    if !config.has_package("acacia-video") {
        return;
    }
    let Some(backends) = backends() else {
        return;
    };
    once.call_once(|| {
        if let Err(error) = acacia_video::install_backends(backends) {
            tracing::warn!("hardware video decode is off: {error}");
        }
    });
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(all(
        feature = "acacia-video",
        feature = "acacia-rendering",
        not(feature = "server"),
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    ))
))]
pub(crate) fn install_video_backends(_app: &App, _config: &RuntimeConfig) {}

#[cfg(all(feature = "acacia-audio", not(feature = "server")))]
pub(crate) fn start_audio_output(app: &mut App, config: &RuntimeConfig) {
    if config.has_package("acacia-audio") && config.output != crate::PlayerOutput::Headless {
        // Output configuration is immutable once the device opens. Register
        // providers first, then open with the loaded project settings.
        app.add_plugin(acacia_audio::AudioPlugin);
    }
}

#[cfg(not(all(feature = "acacia-audio", not(feature = "server"))))]
pub(crate) fn start_audio_output(_app: &mut App, _config: &RuntimeConfig) {}

#[cfg(all(feature = "acacia-audio", feature = "acacia-input", not(feature = "server")))]
fn add_haptic_system(app: &mut App, config: &RuntimeConfig) {
    if config.has_package("acacia-audio") && config.has_package("acacia-input") {
        app.add_system(acacia_ecs::Phase::LateUpdate, drive_haptic_buses);
    }
}

/// Runs once a frame however many fixed steps the frame took, and reads the newest
/// level the mix published, so the motion does not depend on how the mix is blocked.
#[cfg(all(feature = "acacia-audio", feature = "acacia-input", not(feature = "server")))]
fn drive_haptic_buses(
    state: Option<acacia_ecs::ResMut<'_, acacia_audio::Audio>>,
    mixer: Option<acacia_ecs::Res<'_, acacia_audio::AudioMixer>>,
    input: Option<acacia_ecs::ResMut<'_, acacia_input::Input>>,
) {
    if let (Some(mut state), Some(mixer), Some(mut input)) = (state, mixer, input) {
        let input = acacia_input::engine::InputState::of_mut(&mut input);
        acacia_audio::engine::AudioState::of_mut(&mut state)
            .drive_haptics(&mixer, &mut ProviderMotors(&mut input.providers));
    }
}

/// The input devices' providers, as the motors a haptic bus moves. Audio names
/// a device by its input id and leaves reaching it to the host of both packages.
#[cfg(all(feature = "acacia-audio", feature = "acacia-input", not(feature = "server")))]
struct ProviderMotors<'a>(&'a mut acacia_input::InputProviderRegistry);

#[cfg(all(feature = "acacia-audio", feature = "acacia-input", not(feature = "server")))]
impl acacia_audio::HapticMotors for ProviderMotors<'_> {
    fn set_haptics(&mut self, device: u32, low: f32, high: f32, lease_seconds: f32) {
        let device = acacia_input::InputDeviceId(device);
        acacia_input::InputProvider::set_haptics(self.0, device, low, high, lease_seconds);
    }

    fn stop_haptics(&mut self, device: u32) {
        acacia_input::InputProvider::stop_haptics(self.0, acacia_input::InputDeviceId(device));
    }
}

#[cfg(all(test, feature = "acacia-audio", feature = "acacia-input", not(feature = "server")))]
#[path = "../../tests/plugins/base/media.rs"]
mod tests;
