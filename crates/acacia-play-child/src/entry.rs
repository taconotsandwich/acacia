//! The child's entry point: one command line, one process.
//!
//! Only the served arm needs a live engine, and it is the arm this module adds:
//! the manifest arm is the crate's unconditional half, so a child image that
//! links no backend still answers `--emit-script-manifests` through exactly the
//! same parsing and the same emission.

#[cfg(any(test, feature = "play-backend"))]
use std::ffi::OsString;
use std::process::ExitCode;

#[cfg(feature = "play-backend")]
use acacia_asset::RuntimeRole;
#[cfg(feature = "play-backend")]
use acacia_editor_play::PlayModeBackend;
#[cfg(feature = "play-backend")]
use acacia_editor_play::frame_handles::FrameHandleReceiver;

use crate::{Command, emit};

/// What a child image plays: a game's client or its dedicated server, with the
/// ids of the engine packages the image links for it.
///
/// The image's own `main` names it, so the role is a fact of the executable
/// and no argument or message can disagree with what it links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayImage {
    Client(&'static [&'static str]),
    Server(&'static [&'static str]),
}

#[cfg(feature = "play-backend")]
impl PlayImage {
    /// The role the image states in its answer to an entry.
    pub(crate) fn role(self) -> RuntimeRole {
        match self {
            Self::Client(_) => RuntimeRole::Client,
            Self::Server(_) => RuntimeRole::Server,
        }
    }
}

/// The child binary's entry point: this crate's command line, served by the
/// editor's live runtime backend in the role of `image`.
///
/// A generated per-project child image is this function plus the project's
/// script crates, which is what puts the project's records in the very image
/// whose registry `--emit-script-manifests` renders. An image without
/// `play-backend` serves nothing, so it plays neither role.
///
/// # Safety
///
/// Call it as the process's `main`, before any other thread starts: a child
/// that serves Play writes the process environment for CoreCLR, which no other
/// thread may be reading.
pub unsafe fn main(image: PlayImage) -> ExitCode {
    initialize_editor_registry();
    #[cfg(not(feature = "play-backend"))]
    let _ = image;
    #[cfg(feature = "play-backend")]
    {
        // SAFETY: the caller runs this as `main`, before any other thread exists.
        unsafe { acacia_editor_runtime::enable_modifiable_assemblies() };
    }
    let (command, trace_out) = match Command::parse_with_trace(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => return finish(Err(error.to_string())),
    };
    let _trace_guard = match acacia_process_supervisor::init_process_logging(
        acacia_process_supervisor::TraceConfig::new(trace_out),
        "warn",
        None,
    ) {
        Ok(guard) => guard,
        Err(error) => return finish(Err(format!("failed to initialize tracing: {error}"))),
    };
    let _span = tracing::info_span!(target: "acacia::play_child", "play_child_main").entered();
    finish({
        #[cfg(feature = "project-tests")]
        if command == Command::ProjectTests {
            return finish(
                acacia_test_host::worker::serve_stdio(&mut served_backend(image)).map_err(|error| error.to_string()),
            );
        }
        execute_command(command, || {
            #[cfg(feature = "play-backend")]
            {
                serve_stdio(&mut served_backend(image), image.role())
            }
            #[cfg(not(feature = "play-backend"))]
            {
                Err("this inspection image has no Play backend".to_owned())
            }
        })
    })
}

/// The editor's live runtime backend for `image`, inspectable for the domains
/// the session's plugins register and the editor-owned ones linked here.
#[cfg(feature = "play-backend")]
pub(crate) fn served_backend(image: PlayImage) -> acacia_editor_runtime::RuntimePlayBackend {
    use acacia_editor_runtime::RuntimePlayBackend;

    initialize_editor_registry();
    let backend = match image {
        PlayImage::Client(linked_packages) => RuntimePlayBackend::new(linked_packages),
        PlayImage::Server(linked_packages) => RuntimePlayBackend::new_server(linked_packages),
    };
    #[cfg(feature = "editor-package-acacia-editor")]
    let backend = backend.with_inspection_provider(acacia_zone_editor::runtime::ZoneInspectionProvider);
    backend
}

/// Run a command line against `backend`, which plays `role`, and answer with the exit code it
/// earned: zero for a session served to its end or a document written, non-zero
/// for a command line the child refused or a job it could not finish.
#[cfg(feature = "play-backend")]
pub fn run<I>(args: I, backend: &mut dyn PlayModeBackend, role: RuntimeRole) -> ExitCode
where
    I: IntoIterator,
    I::Item: Into<OsString>,
{
    initialize_editor_registry();
    finish(execute(args, || serve_stdio(backend, role)))
}

pub(crate) fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(crate::package_editors::register);
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("acacia-play-child: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The command line, run to completion. The error is the single line the child
/// prints to stderr before exiting non-zero.
#[cfg(any(test, feature = "play-backend"))]
pub(crate) fn execute<I>(args: I, serve: impl FnOnce() -> Result<(), String>) -> Result<(), String>
where
    I: IntoIterator,
    I::Item: Into<OsString>,
{
    execute_command(Command::parse(args).map_err(|error| error.to_string())?, serve)
}

fn execute_command(command: Command, serve: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    match command {
        Command::Serve => serve(),
        Command::ProjectTests => Err("project tests require the project-tests worker entry point".into()),
        Command::EmitEditorDeclarations(path) => {
            emit::emit_editor_declarations(&path).map_err(|error| error.to_string())
        }
        Command::EmitScriptManifests(path) => emit::emit_script_manifests(&path).map_err(|error| error.to_string()),
    }
}

/// Serve `backend`, which plays `role`, over this process's own stdin and stdout.
/// On Unix the session has both to itself: what the game prints goes to standard
/// error, and what it reads is at its end.
#[cfg(feature = "play-backend")]
fn serve_stdio(backend: &mut dyn PlayModeBackend, role: RuntimeRole) -> Result<(), String> {
    #[cfg(unix)]
    let (stdin, stdout) = acacia_process_supervisor::take_stdin()
        .and_then(|stdin| Ok((stdin, acacia_process_supervisor::take_stdout()?)))
        .map_err(|error| format!("taking the standard streams failed: {error}"))?;
    #[cfg(not(unix))]
    let (stdin, stdout) = (std::io::stdin(), std::io::stdout());
    // Without the channel, Play shows its frames through the ring's CPU copy.
    let frames = FrameHandleReceiver::from_env().unwrap_or_else(|error| {
        eprintln!("acacia-play-child: no frame handle channel: {error}");
        None
    });
    crate::serve::run(std::io::BufReader::new(stdin), stdout, backend, role, frames)
        .map_err(|error| format!("serving play mode failed: {error}"))
}
