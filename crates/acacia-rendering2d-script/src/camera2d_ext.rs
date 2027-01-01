//! Sealed script extension on [`acacia_render2d::Camera2D`] for viewport
//! fitting and world/screen coordinate conversion through [`ScriptCtx`].

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_render::ScreenSize;
use acacia_render2d::engine::PixelPerfectDefaults;
use acacia_render2d::{Camera2D, PixelsPerUnit, Render2DSettings};
use acacia_script_host::ctx::ScriptCtx;
use glam::Vec2;

/// Failure returned by [`Camera2DScriptExt`] operations.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Camera2DError {
    #[error("entity is not alive")]
    EntityDead,
    #[error("entity has no Camera2D component")]
    MissingCamera,
    #[error("camera coordinate or world size input must be finite")]
    NonFiniteInput,
    #[error("Camera2D fitting requires positive finite world extents, pixel density and screen size")]
    InvalidViewportFit,
}

/// Script-facing viewport fitting and coordinate-conversion methods on
/// [`Camera2D`], matching C# `Camera2D.FitViewport`, `WorldToScreenPoint`,
/// and `ScreenToWorldPoint`.
///
/// Sealed so game code cannot implement it.
pub trait Camera2DScriptExt: crate::engine::Sealed {
    /// Set `entity`'s [`Camera2D`] zoom to fit the complete positive
    /// world-space extent `world_size` into its viewport using the current
    /// [`ScreenSize`] and [`PixelsPerUnit`].
    fn fit_viewport(ctx: &mut ScriptCtx<'_>, entity: Entity, world_size: Vector2) -> Result<(), Camera2DError>;

    /// Project a world-space point into screen-space pixel coordinates
    /// (top-left origin, +Y down) for `entity`'s [`Camera2D`].
    fn world_to_screen_point(
        ctx: &ScriptCtx<'_>,
        entity: Entity,
        world_point: Vector2,
    ) -> Result<Vector2, Camera2DError>;

    /// Unproject a screen-space pixel point (top-left origin, +Y down) into
    /// world space for `entity`'s [`Camera2D`].
    fn screen_to_world_point(
        ctx: &ScriptCtx<'_>,
        entity: Entity,
        screen_point: Vector2,
    ) -> Result<Vector2, Camera2DError>;
}

fn read_render_settings(ctx: &ScriptCtx<'_>) -> Render2DSettings {
    Render2DSettings::from_resources(
        ctx.resource::<PixelsPerUnit>().as_deref(),
        ctx.resource::<PixelPerfectDefaults>().as_deref(),
    )
}

fn read_camera_context(
    ctx: &ScriptCtx<'_>,
    entity: Entity,
) -> Result<(Camera2D, Vec2, ScreenSize, Render2DSettings), Camera2DError> {
    if !ctx.is_alive(entity) {
        return Err(Camera2DError::EntityDead);
    }
    let camera = *ctx.get_on::<Camera2D>(entity).ok_or(Camera2DError::MissingCamera)?;
    let position = ctx
        .get_on::<WorldTransform2D>(entity)
        .map(|transform| transform.position())
        .or_else(|| {
            ctx.get_on::<Transform2D>(entity)
                .map(|transform| transform.local_position())
        })
        .unwrap_or(Vector2::ZERO);
    let screen = ctx.resource::<ScreenSize>().map(|screen| *screen).unwrap_or_default();
    let settings = read_render_settings(ctx);
    Ok((camera, position.to_glam(), screen, settings))
}

impl Camera2DScriptExt for Camera2D {
    fn fit_viewport(ctx: &mut ScriptCtx<'_>, entity: Entity, world_size: Vector2) -> Result<(), Camera2DError> {
        if !world_size.is_finite() {
            return Err(Camera2DError::NonFiniteInput);
        }
        if !ctx.is_alive(entity) {
            return Err(Camera2DError::EntityDead);
        }
        let screen = ctx.resource::<ScreenSize>().map(|screen| *screen).unwrap_or_default();
        let settings = read_render_settings(ctx);
        let camera = ctx.get_on_mut::<Camera2D>(entity).ok_or(Camera2DError::MissingCamera)?;
        let zoom = acacia_render2d::engine::camera_2d_fit_zoom(camera, world_size.to_glam(), &screen, &settings)
            .ok_or(Camera2DError::InvalidViewportFit)?;
        camera.set_zoom(zoom);
        Ok(())
    }

    fn world_to_screen_point(
        ctx: &ScriptCtx<'_>,
        entity: Entity,
        world_point: Vector2,
    ) -> Result<Vector2, Camera2DError> {
        if !world_point.is_finite() {
            return Err(Camera2DError::NonFiniteInput);
        }
        let (camera, position, screen, settings) = read_camera_context(ctx, entity)?;
        Ok(acacia_render2d::world_to_screen(&camera, position, world_point.to_glam(), &screen, &settings).to_script())
    }

    fn screen_to_world_point(
        ctx: &ScriptCtx<'_>,
        entity: Entity,
        screen_point: Vector2,
    ) -> Result<Vector2, Camera2DError> {
        if !screen_point.is_finite() {
            return Err(Camera2DError::NonFiniteInput);
        }
        let (camera, position, screen, settings) = read_camera_context(ctx, entity)?;
        Ok(acacia_render2d::screen_to_world(&camera, position, screen_point.to_glam(), &screen, &settings).to_script())
    }
}

#[cfg(test)]
#[path = "tests/camera2d_ext.rs"]
mod tests;
