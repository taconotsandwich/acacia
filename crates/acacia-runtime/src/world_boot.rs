use acacia_app::App;

#[cfg(any(not(target_arch = "wasm32"), feature = "acacia-rendering"))]
use crate::RuntimeConfig;
use crate::RuntimeError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_startup_node(
    app: &mut App,
    data_dir: &std::path::Path,
    config: &RuntimeConfig,
) -> Result<(), RuntimeError> {
    let Some(node_path) = config.startup_node_bin.as_deref().map(|path| data_dir.join(path)) else {
        tracing::info!("no startup node configured; starting with an empty world");
        return Ok(());
    };

    if !node_path.exists() {
        return Err(RuntimeError::Startup(format!(
            "startup node {} does not exist",
            node_path.display()
        )));
    }

    let display_path = node_path.display().to_string();
    let bytes = std::fs::read(&node_path)?;
    load_startup_node_bytes(app, &display_path, &bytes)?;
    tracing::info!(
        "loaded startup node {}{}",
        display_path,
        config
            .startup_world
            .as_deref()
            .map(|world| format!(" from {world}"))
            .unwrap_or_default()
    );
    Ok(())
}

pub(crate) fn load_startup_node_bytes(app: &mut App, path_display: &str, bytes: &[u8]) -> Result<(), RuntimeError> {
    let node_file = acacia_node::binary::read::read_binary(bytes)?;
    acacia_node::load_registered_node_file(&mut app.world, path_display, &node_file)?;
    Ok(())
}

/// Apply the project's build-time-compiled renderer onto the plugin-assembled
/// pipeline. The producer (`acacia-build`) compiles the project's camera
/// renderer assets plus their feature assets and bakes each `AcaciaRendererConfig`
/// into the runtime manifest; this decodes the default renderer of the camera
/// kind the build draws through (Camera2D in a 2D-only build, Camera3D
/// otherwise) and merges its features onto the live `AcaciaRenderPipeline` through the
/// render crate's constructor registry, which each render package populated
/// during its plugin build. Every other baked renderer of that camera kind is
/// first composed onto the plugin baseline into `CameraRenderers`, for the
/// cameras that name it. There is no C#-at-boot renderer resolution -- the
/// managed roundtrip this replaced is gone.
///
/// Called once during boot on every player -- native C#-script, native
/// Rust-script, and wasm -- before the startup node and first frame, and only
/// when the `acacia-rendering` feature is compiled in: a renderer-less binary has
/// no pipeline to merge onto. A clean no-op when the project baked no renderer
/// payload (the plugin default stands). A malformed payload, an unknown feature
/// id, or a missing registry/pipeline is a hard failure. A feature a renderer
/// turns on that its rendering path draws without is logged once here, and the
/// renderer draws without it. The error type is the portable `String` because
/// `RuntimeError::Startup` is absent on wasm.
#[cfg(feature = "acacia-rendering")]
pub(crate) fn apply_project_renderer_merge(
    world: &mut acacia_ecs::World,
    config: &RuntimeConfig,
) -> Result<(), crate::player_composition::PlayerCompositionError> {
    let draws_2d = config.is_2d_only();
    let default = if draws_2d {
        config.renderers.default_camera2d
    } else {
        config.renderers.default_camera3d
    };
    for renderer in &config.renderers.renderers {
        if Some(renderer.id) == default {
            continue;
        }
        let pipeline = decode_baked_renderer(&renderer.pipeline)?;
        let kind = if acacia_render::config::is_2d_renderer_config(&pipeline) {
            acacia_render::CameraSourceKind::Camera2D
        } else {
            acacia_render::CameraSourceKind::Camera3D
        };
        if acacia_render::config::is_2d_renderer_config(&pipeline) != draws_2d
            && !world
                .get_resource::<acacia_render::CameraRenderers>()
                .is_some_and(|renderers| renderers.kind_pipeline(kind).is_some())
        {
            continue;
        }
        let dropped = acacia_render::config::compose_camera_renderer(world, renderer.id, kind, &pipeline)?;
        log_dropped_features(&dropped);
    }
    for (kind, renderer) in [
        (
            acacia_render::CameraSourceKind::Camera2D,
            config.renderers.default_camera2d,
        ),
        (
            acacia_render::CameraSourceKind::Camera3D,
            config.renderers.default_camera3d,
        ),
    ] {
        let Some(renderer) = renderer else {
            continue;
        };
        if config.renderers.pipeline(renderer).is_none() {
            continue;
        }
        if Some(renderer) != default
            && !world
                .get_resource::<acacia_render::CameraRenderers>()
                .is_some_and(|renderers| renderers.pipeline(renderer).is_some())
        {
            continue;
        }
        if world.get_resource::<acacia_render::CameraRenderers>().is_none() {
            world.insert_resource(acacia_render::CameraRenderers::default());
        }
        world
            .resource_mut::<acacia_render::CameraRenderers>()
            .set_default(kind, renderer);
    }
    let Some(payload) = default.and_then(|id| config.renderers.pipeline(id)) else {
        return Ok(());
    };
    let pipeline = decode_baked_renderer(payload)?;
    log_dropped_features(&acacia_render::config::apply_authored_pipeline(world, &pipeline)?);
    #[cfg(feature = "acacia-rendering2d")]
    acacia_render2d::apply_sort_settings(world, &pipeline);
    tracing::info!("applied build-compiled project renderer (additive startup merge)");
    Ok(())
}

#[cfg(feature = "acacia-rendering")]
fn log_dropped_features(dropped: &[String]) {
    for message in dropped {
        tracing::error!("project renderer: {message}");
    }
}

#[cfg(feature = "acacia-rendering")]
fn decode_baked_renderer(
    payload: &[u8],
) -> Result<acacia_render::AcaciaRendererConfig, crate::player_composition::PlayerCompositionError> {
    acacia_render::AcaciaRendererConfig::from_binary(payload)
        .map_err(crate::player_composition::PlayerCompositionError::MalformedBakedRenderer)
}

#[cfg(all(test, feature = "server"))]
#[path = "tests/world_boot/server_world_tests/mod.rs"]
mod server_world_tests;
