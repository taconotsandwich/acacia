//! What draws Play. A presenter linked into the play child opens the device a
//! session draws with, shows its frames in the Game View and captures them;
//! with none linked, Play runs the game headless and draws nothing.

use std::path::Path;

use acacia_app::App;
use acacia_asset::RuntimeRole;
use acacia_ecs::{FrameExecution, World};
use acacia_editor_play::{PlayError, PresentTarget, RenderedFrame, SharedFrameSlots};
use acacia_loader::RendererManifest;
use acacia_runtime::{OffscreenScreen, PlayerComposition, PlayerGraphics, PlayerOutput};

use super::{RuntimePlayBackend, app_stack, project_config};

/// The adapter a session's device opens on, from the project's graphics
/// settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayAdapter {
    /// The project's settings as authored.
    Project,
    /// The project's settings, on the backend the editor runs: the device of
    /// a session that draws for the Game View or for a screenshot.
    Editor,
    /// The project's settings, on a hardware adapter only.
    Hardware,
    /// The project's settings, on the software rasterizer.
    Software,
}

/// The device, Game View and frame capture of a session that draws.
pub trait PlayPresenter: Sync {
    /// The camera renderers the project's build bakes for `packages`.
    fn renderers(&self, project_root: &Path, packages: &[String]) -> Result<RendererManifest, PlayError>;

    /// A device of its own on `adapter`, with the editor's shaders, for an
    /// app built on the player's assembly.
    fn device(&self, project_root: &Path, adapter: PlayAdapter) -> Result<PlayerGraphics, PlayError>;

    /// Open a device on `adapter` in `app`, which runs the minimal plugins,
    /// keeping one it already holds, and the graphics the player's assembly
    /// draws with on it.
    fn install_device(
        &self,
        app: &mut App,
        project_root: &Path,
        adapter: PlayAdapter,
    ) -> Result<PlayerGraphics, PlayError>;

    /// Map the ring `present` names and make the game draw into a target of
    /// its size, in place of the ring and target it drew into before. A ring
    /// that keeps its frames on the GPU takes the textures in `shared`.
    /// Whether the session presents: one without a device does not.
    fn open(
        &self,
        world: &mut World,
        present: &PresentTarget,
        shared: &mut Option<SharedFrameSlots>,
    ) -> Result<bool, PlayError>;

    /// Hand the frame the last tick drew to the ring.
    fn present(&self, world: &mut World) -> Result<(), PlayError>;

    /// Wait until the frames handed to a ring on the GPU are ready in it.
    fn flush(&self, world: &World);

    /// Write the frame the session last presented to `output`, refusing a
    /// size other than the ring's. A session that does not present answers
    /// with nothing.
    fn save_presented(
        &self,
        world: &World,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<Option<RenderedFrame>, PlayError>;

    /// Draw `app`'s world at `width` by `height` once every asset it names is
    /// in, and write the frame to `output`.
    fn capture(&self, app: &mut App, width: u32, height: u32, output: &Path) -> Result<RenderedFrame, PlayError>;

    /// Sync the compiled project shader library from `store` for `target`
    /// into `world`'s `ShaderVariantCache`, when rendering is active.
    fn sync_project_shaders(
        &self,
        _world: &mut World,
        _store: &acacia_asset::ProjectImportStore,
        _target: &acacia_asset::ImportTarget,
    ) -> Result<(), PlayError> {
        Ok(())
    }
}

/// What a session without a view answers to whoever asks it for a frame.
pub(super) fn no_picture() -> PlayError {
    PlayError::backend("this game has no picture: its launch value `instance.view` is `headless`")
}

/// The presenter that draws Play, if one is linked.
pub(super) fn linked() -> Option<&'static dyn PlayPresenter> {
    acacia_editor_protocol::editor_registry()
        .entries::<&'static dyn PlayPresenter>()
        .first()
        .copied()
}

/// The graphics for a headless app of a project that enables `acacia-rendering`.
pub(super) fn install_device(
    app: &mut App,
    project_root: &Path,
    adapter: PlayAdapter,
) -> Result<PlayerGraphics, PlayError> {
    linked()
        .ok_or_else(|| {
            PlayError::backend(
                "this project enables acacia-rendering, and this Play host links no presenter \
                 to draw it with",
            )
        })?
        .install_device(app, project_root, adapter)
}

/// Build `app` on the player's plugin assembly for the project at
/// `project_root`, with a device from `presenter` on `adapter` only with
/// rendering enabled. The composition still owes the app the project's camera
/// renderers, which merge once the authored settings are in, as they do in the
/// player.
pub(super) fn build_player_app(
    app: &mut App,
    presenter: &dyn PlayPresenter,
    project_root: &Path,
    managed: bool,
    screen: OffscreenScreen,
    adapter: PlayAdapter,
) -> Result<PlayerComposition, PlayError> {
    let packages = project_config::engine_packages(project_root, RuntimeRole::Client)?;
    let renderers = presenter.renderers(project_root, &packages)?;
    let graphics = if packages.iter().any(|package| package == "acacia-rendering") {
        presenter.device(project_root, adapter)?
    } else {
        PlayerGraphics::Open
    };
    let composition = PlayerComposition::new(packages, renderers, PlayerOutput::Offscreen(screen));
    assemble_player(app, &composition, graphics)?;
    if managed {
        app_stack::install_scripting(app, true);
    }
    Ok(composition)
}

/// Build `app` on the player's plugin assembly as a headless player of the
/// project at `project_root` does, with no device and no screen of its host's.
/// A host linking `linked_packages` that lacks one of the project's packages
/// refuses to play it. The composition still owes the app the project's window
/// settings and camera renderers, which follow the authored settings.
pub(super) fn build_headless_app(
    app: &mut App,
    project_root: &Path,
    managed: bool,
    linked_packages: &[&str],
) -> Result<PlayerComposition, PlayError> {
    let packages = project_config::linked_engine_packages(project_root, RuntimeRole::Client, linked_packages)?;
    // The renderers a build bakes for the player, which a presenter names
    // without a device. A game that draws nothing plays without one linked.
    let renderers = match linked() {
        Some(presenter) => presenter.renderers(project_root, &packages)?,
        None => RendererManifest::default(),
    };
    let composition = PlayerComposition::new(packages, renderers, PlayerOutput::Headless);
    assemble_player(app, &composition, PlayerGraphics::Open)?;
    if managed {
        app_stack::install_scripting(app, false);
    }
    Ok(composition)
}

fn assemble_player(app: &mut App, composition: &PlayerComposition, graphics: PlayerGraphics) -> Result<(), PlayError> {
    app.add_plugins(acacia_app::DefaultPlugins);
    composition
        .add_plugins(app, graphics)
        .map_err(|error| PlayError::backend(format!("failed to assemble the player's plugins: {error}")))
}

impl RuntimePlayBackend {
    /// Present into `present` from the next `enter`, or at once in a session
    /// that already presents: a paused Game View repaints the current world
    /// at its new size and scale without the game advancing, as a running
    /// one does until its next frame, including before the first update.
    pub(super) fn present_into(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let presenting = match (self.session.as_mut(), linked()) {
            (Some(session), _) if session.headless => return Err(no_picture()),
            (Some(_), _) if self.present.is_none() => {
                return Err(PlayError::backend(
                    "this play session was entered without a Game View to present into; \
                     stop and play again to show it",
                ));
            }
            (Some(session), Some(presenter)) => presenter
                .open(&mut session.app.world, &present, &mut self.frame_slots)?
                .then_some(presenter),
            _ => None,
        };
        self.present = Some(present);
        self.sync_game_screen();
        if let Some(presenter) = presenting {
            self.redraw(presenter)?;
        }
        Ok(())
    }

    /// Draw the world as it is now into the ring, without running the game's
    /// update, so the frame number stays where it is.
    fn redraw(&mut self, presenter: &dyn PlayPresenter) -> Result<(), PlayError> {
        let Some(session) = self.session.as_mut() else {
            return Ok(());
        };
        let frame = session.frame;
        if let Err(panic) = session.app.run_frame_guarded(FrameExecution::RenderOnly) {
            return Err(self.end_panicked_session(format!("panic redrawing frame {frame}: {}", panic.message)));
        }
        presenter.present(&mut session.app.world)?;
        // The editor reads the new ring once this answers, so the redrawn
        // frame is in it by then, as it is in a ring in memory.
        presenter.flush(&session.app.world);
        Ok(())
    }
}
