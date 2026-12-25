//! [`Application`], the twin of the managed `Application`: the play state,
//! the quit request, the frame-demand policies and the frame-rate cap, read
//! and written through the host's [`AppExit`], [`FrameDemand`] and
//! [`PlayerSettings`] resources.
//!
//! `AppExit` and `FrameDemand` are interior-mutable, so every member reads
//! them shared: a declared script declares them `resource_read`. The cap is a
//! field of `PlayerSettings`, so setting it borrows that resource for writing:
//! a declared script declares it `resource_write`, or `resource_read` when it
//! only reads the cap.

use acacia_app::{AppExit, FrameDemand, FrameRenderMode, FrameUpdateMode, PlayerSettings};
use acacia_scripting_core::StatusCode;

use super::ScriptCtx;

/// The application's play state, quit request and frame-demand policies.
///
/// A host that exposes no [`AppExit`] is always playing and refuses a quit;
/// one that exposes no [`FrameDemand`] has no modes to read and refuses every
/// frame-demand write; one that exposes no [`PlayerSettings`] has no cap to
/// read and refuses a new one. Each refusal is [`StatusCode::NotReady`].
pub struct Application;

impl Application {
    /// Whether the application is still playing: true until a quit is
    /// requested.
    pub fn is_playing(ctx: &ScriptCtx<'_>) -> bool {
        ctx.resource::<AppExit>().is_none_or(|exit| !exit.is_requested())
    }

    /// Request the application to quit with `exit_code`. The first request
    /// sets the code the process exits with; a browser player has no process
    /// to end, so there the request does nothing.
    pub fn quit(ctx: &ScriptCtx<'_>, exit_code: i32) -> Result<(), StatusCode> {
        if cfg!(target_arch = "wasm32") {
            return Ok(());
        }
        let exit = ctx.resource::<AppExit>().ok_or(StatusCode::NotReady)?;
        exit.request_with_code(exit_code);
        Ok(())
    }

    /// Whether gameplay updates run continuously or on demand.
    pub fn update_mode(ctx: &ScriptCtx<'_>) -> Option<FrameUpdateMode> {
        ctx.resource::<FrameDemand>().map(|demand| demand.update_mode())
    }

    /// Run gameplay updates continuously or on demand.
    pub fn set_update_mode(ctx: &ScriptCtx<'_>, mode: FrameUpdateMode) -> Result<(), StatusCode> {
        frame_demand(ctx, |demand| demand.set_update_mode(mode))
    }

    /// Whether rendering runs continuously or on demand.
    pub fn render_mode(ctx: &ScriptCtx<'_>) -> Option<FrameRenderMode> {
        ctx.resource::<FrameDemand>().map(|demand| demand.render_mode())
    }

    /// Render continuously or on demand.
    pub fn set_render_mode(ctx: &ScriptCtx<'_>, mode: FrameRenderMode) -> Result<(), StatusCode> {
        frame_demand(ctx, |demand| demand.set_render_mode(mode))
    }

    /// Request one gameplay update when updates are on demand.
    pub fn request_update(ctx: &ScriptCtx<'_>) -> Result<(), StatusCode> {
        frame_demand(ctx, FrameDemand::request_update)
    }

    /// Request one rendered frame when rendering is on demand.
    pub fn request_render(ctx: &ScriptCtx<'_>) -> Result<(), StatusCode> {
        frame_demand(ctx, FrameDemand::request_render)
    }

    /// Request one gameplay update and one rendered frame.
    pub fn request_frame(ctx: &ScriptCtx<'_>) -> Result<(), StatusCode> {
        frame_demand(ctx, FrameDemand::request_frame)
    }

    /// The most frames the player starts each second. A rate of zero or
    /// below sets no cap: frames follow the display refresh while the
    /// present mode waits for it, and run uncapped while it does not.
    pub fn target_frame_rate(ctx: &ScriptCtx<'_>) -> Option<i32> {
        ctx.resource::<PlayerSettings>()
            .map(|settings| settings.target_frame_rate)
    }

    /// Cap the frames the player starts each second at `rate`, from the next
    /// frame on; a rate of zero or below removes the cap. The player
    /// settings saved with the game are not changed.
    pub fn set_target_frame_rate(ctx: &mut ScriptCtx<'_>, rate: i32) -> Result<(), StatusCode> {
        let mut settings = ctx.resource_mut::<PlayerSettings>().ok_or(StatusCode::NotReady)?;
        settings.target_frame_rate = rate;
        Ok(())
    }
}

/// Apply `request` to the host's frame demand, refused when there is none.
fn frame_demand(ctx: &ScriptCtx<'_>, request: impl FnOnce(&FrameDemand)) -> Result<(), StatusCode> {
    let demand = ctx.resource::<FrameDemand>().ok_or(StatusCode::NotReady)?;
    request(&demand);
    Ok(())
}
