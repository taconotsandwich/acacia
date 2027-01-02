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

use alloc::string::String;

use acacia_app::{AppExit, FrameDemand, FrameRenderMode, FrameUpdateMode, PlayerSettings};

use super::{ApplicationError, ScriptCtx};

const OPEN_URL_OK: u8 = 0;
const OPEN_URL_INVALID_URL: u8 = 1;
const OPEN_URL_UNSUPPORTED_PLATFORM: u8 = 2;
const OPEN_URL_UNAVAILABLE: u8 = 3;
const OPEN_URL_SPAWN_PROCESS: u8 = 4;

/// Why [`Application::open_url`] could not open a URL.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpenUrlError {
    /// The URL is not a valid absolute URI.
    #[error("URL must be absolute")]
    InvalidUrl,
    /// This runtime platform has no external URL opener (browser, Android, iOS).
    #[error("opening external URLs is not supported on this platform")]
    UnsupportedPlatform,
    /// No host application seam is installed in this build.
    #[error("application services are not available in this build")]
    Unavailable,
    /// The platform shell failed to start the URL opener.
    #[error("failed to start URL opener: {0}")]
    SpawnProcess(String),
}

/// Host seam for process-wide application queries and actions that cannot live
/// in a plugin image's own statics: native payload directories and external URL
/// launching.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ApplicationSeam {
    native_library_directory: fn(&mut String),
    native_resource_directory: fn(&mut String),
    open_url: fn(&str, &mut String) -> u8,
}

impl ApplicationSeam {
    /// A seam reaching no host application services: directories are empty and
    /// `open_url` answers [`OpenUrlError::Unavailable`].
    pub fn unavailable() -> Self {
        Self {
            native_library_directory: String::clear,
            native_resource_directory: String::clear,
            open_url: |_, _| OPEN_URL_UNAVAILABLE,
        }
    }

    /// Construct a custom seam from explicit callbacks.
    pub fn from_fns(
        native_library_directory: fn(&mut String),
        native_resource_directory: fn(&mut String),
        open_url: fn(&str, &mut String) -> u8,
    ) -> Self {
        Self {
            native_library_directory,
            native_resource_directory,
            open_url,
        }
    }

    /// The seam for the host image that owns process payload state and the
    /// native URL opener.
    #[cfg(feature = "assets")]
    pub fn local() -> Self {
        Self {
            native_library_directory: |out| {
                out.clear();
                if let Some(path) = acacia_scripting_ffi::ffi::application::native_library_directory_path() {
                    out.push_str(&path.to_string_lossy());
                }
            },
            native_resource_directory: |out| {
                out.clear();
                if let Some(path) = acacia_scripting_ffi::ffi::application::native_resource_directory_path() {
                    out.push_str(&path.to_string_lossy());
                }
            },
            open_url: |url, detail| {
                detail.clear();
                match acacia_scripting_ffi::ffi::application::open_url(url) {
                    Ok(()) => OPEN_URL_OK,
                    Err(acacia_scripting_ffi::ffi::application::NativeOpenUrlError::InvalidUrl) => OPEN_URL_INVALID_URL,
                    Err(acacia_scripting_ffi::ffi::application::NativeOpenUrlError::UnsupportedPlatform) => {
                        OPEN_URL_UNSUPPORTED_PLATFORM
                    }
                    Err(acacia_scripting_ffi::ffi::application::NativeOpenUrlError::SpawnProcess(message)) => {
                        detail.push_str(&message);
                        OPEN_URL_SPAWN_PROCESS
                    }
                }
            },
        }
    }
}

impl Default for ApplicationSeam {
    fn default() -> Self {
        #[cfg(feature = "assets")]
        {
            Self::local()
        }
        #[cfg(not(feature = "assets"))]
        {
            Self::unavailable()
        }
    }
}

/// The application's play state, quit request and frame-demand policies.
///
/// A host that exposes no [`AppExit`] is always playing and refuses a quit;
/// one that exposes no [`FrameDemand`] has no modes to read and refuses every
/// frame-demand write; one that exposes no [`PlayerSettings`] has no cap to
/// read and refuses a new one. Each refusal is [`ApplicationError::Unavailable`].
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
    pub fn quit(ctx: &ScriptCtx<'_>, exit_code: i32) -> Result<(), ApplicationError> {
        if cfg!(target_arch = "wasm32") {
            return Ok(());
        }
        let exit = ctx.resource::<AppExit>().ok_or(ApplicationError::Unavailable)?;
        exit.request_with_code(exit_code);
        Ok(())
    }

    /// Whether gameplay updates run continuously or on demand.
    pub fn update_mode(ctx: &ScriptCtx<'_>) -> Option<FrameUpdateMode> {
        ctx.resource::<FrameDemand>().map(|demand| demand.update_mode())
    }

    /// Run gameplay updates continuously or on demand.
    pub fn set_update_mode(ctx: &ScriptCtx<'_>, mode: FrameUpdateMode) -> Result<(), ApplicationError> {
        frame_demand(ctx, |demand| demand.set_update_mode(mode))
    }

    /// Whether rendering runs continuously or on demand.
    pub fn render_mode(ctx: &ScriptCtx<'_>) -> Option<FrameRenderMode> {
        ctx.resource::<FrameDemand>().map(|demand| demand.render_mode())
    }

    /// Render continuously or on demand.
    pub fn set_render_mode(ctx: &ScriptCtx<'_>, mode: FrameRenderMode) -> Result<(), ApplicationError> {
        frame_demand(ctx, |demand| demand.set_render_mode(mode))
    }

    /// Request one gameplay update when updates are on demand.
    pub fn request_update(ctx: &ScriptCtx<'_>) -> Result<(), ApplicationError> {
        frame_demand(ctx, FrameDemand::request_update)
    }

    /// Request one rendered frame when rendering is on demand.
    pub fn request_render(ctx: &ScriptCtx<'_>) -> Result<(), ApplicationError> {
        frame_demand(ctx, FrameDemand::request_render)
    }

    /// Request one gameplay update and one rendered frame.
    pub fn request_frame(ctx: &ScriptCtx<'_>) -> Result<(), ApplicationError> {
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
    pub fn set_target_frame_rate(ctx: &mut ScriptCtx<'_>, rate: i32) -> Result<(), ApplicationError> {
        let mut settings = ctx
            .resource_mut::<PlayerSettings>()
            .ok_or(ApplicationError::Unavailable)?;
        settings.target_frame_rate = rate;
        Ok(())
    }

    /// The native library payload directory for the current player or
    /// editor-play session, or an empty string on browser builds or when no
    /// host application seam is installed.
    pub fn native_library_directory(ctx: &ScriptCtx<'_>) -> String {
        let mut path = String::new();
        (ctx.seams().application().native_library_directory)(&mut path);
        path
    }

    /// The native resource payload directory for the current player or
    /// editor-play session, or an empty string on browser builds or when no
    /// host application seam is installed.
    pub fn native_resource_directory(ctx: &ScriptCtx<'_>) -> String {
        let mut path = String::new();
        (ctx.seams().application().native_resource_directory)(&mut path);
        path
    }

    /// Open an absolute external URL of any scheme using the platform shell.
    pub fn open_url(ctx: &ScriptCtx<'_>, url: &str) -> Result<(), OpenUrlError> {
        let mut detail = String::new();
        match (ctx.seams().application().open_url)(url, &mut detail) {
            OPEN_URL_OK => Ok(()),
            OPEN_URL_INVALID_URL => Err(OpenUrlError::InvalidUrl),
            OPEN_URL_UNSUPPORTED_PLATFORM => Err(OpenUrlError::UnsupportedPlatform),
            OPEN_URL_UNAVAILABLE => Err(OpenUrlError::Unavailable),
            OPEN_URL_SPAWN_PROCESS => Err(OpenUrlError::SpawnProcess(detail)),
            _ => Err(OpenUrlError::Unavailable),
        }
    }
}

/// Apply `request` to the host's frame demand, refused when there is none.
fn frame_demand(ctx: &ScriptCtx<'_>, request: impl FnOnce(&FrameDemand)) -> Result<(), ApplicationError> {
    let demand = ctx.resource::<FrameDemand>().ok_or(ApplicationError::Unavailable)?;
    request(&demand);
    Ok(())
}
