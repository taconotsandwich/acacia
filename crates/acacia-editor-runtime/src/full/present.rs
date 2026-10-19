//! Play drawn the way the built player draws it. A session that presents runs
//! on the player's own plugin assembly for the project, renders offscreen into
//! a target the size of the Game View, and every step hands its last frame to
//! the ring the editor shows: read back into the ring's memory, or copied on
//! the GPU into the texture of one of its slots.

use std::path::Path;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{FrameExecution, Resource, World};
use acacia_editor_play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor_play::{PlayError, PresentTarget, RenderedFrame, SharedFrameSlots};
use acacia_gpu::{read_texture_rgba8_into, GpuDevice, GraphicsConfig, TextureStore};
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};
use acacia_runtime::{PlayerComposition, PlayerGraphics, PlayerOutput};

use super::{app_stack, offscreen_render, project_config, RuntimePlayBackend};

mod slots;

use slots::GpuSlots;

/// The ring a presenting session writes its frames into. It lives in the
/// session's world beside the frame target it reads, and goes with it.
struct Presenter {
    ring: Arc<FrameRing>,
    /// The slots' textures, for a ring that keeps its frames on the GPU.
    slots: Option<GpuSlots>,
    /// Whether the target holds a frame the game drew at the ring's size.
    drawn: bool,
}

impl Resource for Presenter {}

/// The project's graphics settings, on the backend the editor runs.
pub(super) fn graphics_config(project_root: &Path) -> Result<GraphicsConfig, PlayError> {
    let mut config = project_config::graphics_config(project_root)?;
    if let Some(backend) =
        acacia_runtime::graphics_backend_override().map_err(PlayError::backend)?
    {
        config.backend = backend;
    }
    Ok(config)
}

/// Build an app on the player's plugin assembly for the project at
/// `project_root`, drawing with a device of its own opened from `graphics`.
/// The composition still owes the app the project's camera renderers, which
/// merge once the authored settings are in, as they do in the player.
pub(super) fn build_player_app(
    project_root: &Path,
    managed: bool,
    screen: acacia_runtime::OffscreenScreen,
    graphics: &GraphicsConfig,
) -> Result<(App, PlayerComposition), PlayError> {
    let packages = project_config::engine_packages(project_root)?;
    let renderers = acacia_render::config::compile_project_renderers(
        project_root,
        &acacia_asset::ImportTarget::editor(),
        &packages,
    )
    .map_err(|error| {
        PlayError::backend(format!(
            "failed to compile the project's camera renderers: {error}"
        ))
    })?;
    let device = app_stack::create_offscreen_gpu(graphics)
        .map_err(|error| PlayError::backend(format!("no GPU adapter: {error}")))?;
    let composition = PlayerComposition::new(packages, renderers, PlayerOutput::Offscreen(screen));
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    composition
        .add_plugins(
            &mut app,
            PlayerGraphics::Device {
                device,
                shaders: app_stack::shader_library(),
            },
        )
        .map_err(|error| {
            PlayError::backend(format!("failed to assemble the player's plugins: {error}"))
        })?;
    // The editor's input reaches the game through the same provider the
    // headless session reads.
    #[cfg(feature = "editor-package-acacia-input")]
    if app
        .world
        .get_resource::<acacia_input::InputResource>()
        .is_some()
    {
        super::input::install_input_resource(&mut app);
    }
    if managed {
        app_stack::install_scripting(&mut app);
    }
    Ok((app, composition))
}

/// Map the ring `present` names and make the game draw into a target of its
/// size, in place of the ring and target the session presented into before.
/// A ring that keeps its frames on the GPU takes the textures in `shared`.
pub(super) fn open(
    world: &mut World,
    present: &PresentTarget,
    shared: &mut Option<SharedFrameSlots>,
) -> Result<(), PlayError> {
    let ring = FrameRing::open(&present.ring_path, present.generation).map_err(|error| {
        PlayError::backend(format!(
            "failed to open the frame ring at {}: {error}",
            present.ring_path.display()
        ))
    })?;
    if (ring.width(), ring.height()) != (present.width, present.height) {
        return Err(PlayError::backend(format!(
            "the frame ring at {} holds {}x{} frames, not the {}x{} the Game View shows",
            present.ring_path.display(),
            ring.width(),
            ring.height(),
            present.width,
            present.height
        )));
    }
    let ring = Arc::new(ring);
    let gpu = world
        .get_resource::<GpuDevice>()
        .ok_or_else(|| PlayError::backend("the play session has no GPU device"))?
        .clone();
    let slots = match ring.storage() {
        FrameStorage::Memory => None,
        FrameStorage::Gpu => Some(GpuSlots::import(&gpu, &ring, shared.take())?),
    };
    let previous = world
        .get_resource::<FrameTarget>()
        .map(|target| (target.texture, target.width, target.height));
    let resized =
        previous.is_none_or(|(_, width, height)| (width, height) != (ring.width(), ring.height()));
    let drawn = !resized
        && world
            .get_resource::<Presenter>()
            .is_some_and(|presenter| presenter.drawn);
    if resized {
        let textures = world
            .get_resource_mut::<TextureStore>()
            .ok_or_else(|| PlayError::backend("the play session has no texture store"))?;
        // Release the store's owner without destroying the texture: a frame
        // still in flight may hold it until it completes.
        if let Some((texture, _, _)) = previous {
            let _ = textures.release(texture);
        }
        let target = FrameTargetDescriptor::game_view(ring.width(), ring.height())
            .with_debug_readback()
            .create(&gpu, textures);
        world.insert_resource(target);
    }
    world.insert_resource(Presenter { ring, slots, drawn });
    Ok(())
}

/// Hand the frame the last tick drew to a free slot and publish it. With
/// every slot taken the frame is dropped, and the game keeps its own pace
/// while the editor shows the newest frame it has.
pub(super) fn present_frame(world: &mut World) -> Result<(), PlayError> {
    let Some(presenter) = world.get_resource_mut::<Presenter>() else {
        return Ok(());
    };
    presenter.drawn = true;
    let world = &*world;
    let presenter = world.resource::<Presenter>();
    let (Some(gpu), Some(target), Some(textures)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<FrameTarget>(),
        world.get_resource::<TextureStore>(),
    ) else {
        return Err(PlayError::backend(
            "the presenting play session has no frame target to read",
        ));
    };
    let texture = textures
        .texture(target.texture)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    if let Some(slots) = &presenter.slots {
        return slots.copy(&gpu, &presenter.ring, texture);
    }
    let Some(mut slot) = presenter.ring.begin_write() else {
        return Ok(());
    };
    pollster::block_on(read_texture_rgba8_into(
        &gpu,
        texture,
        target.width,
        target.height,
        slot.bytes_mut(),
        presenter.ring.row_stride() as usize,
    ))
    .map_err(|error| {
        PlayError::backend(format!("failed to read the presented frame back: {error}"))
    })?;
    slot.commit();
    Ok(())
}

/// Write the frame a presenting session last drew to `output`, which is the
/// frame the Game View shows. Play draws at the Game View's size only, so a
/// frame of another size is refused. A session that does not present
/// answers with nothing.
pub(super) fn save_presented_frame(
    world: &World,
    width: u32,
    height: u32,
    output: &Path,
) -> Result<Option<RenderedFrame>, PlayError> {
    let Some(presenter) = world.get_resource::<Presenter>() else {
        return Ok(None);
    };
    let presented = (presenter.ring.width(), presenter.ring.height());
    if (width, height) != presented {
        return Err(PlayError::backend(format!(
            "Play draws the Game View at {}x{}, and a frame rendered in Play is the frame \
             it draws; ask for {}x{} or leave the size out",
            presented.0, presented.1, presented.0, presented.1
        )));
    }
    if !presenter.drawn {
        return Err(PlayError::backend(
            "Play has not drawn a frame at the Game View's size yet; step it first",
        ));
    }
    offscreen_render::save_frame_target(world, output).map(Some)
}

impl RuntimePlayBackend {
    /// Present into `present` from the next `enter`, or at once in a session
    /// that already presents: a paused Game View repaints the current world
    /// at its new size and scale without the game advancing, as a running
    /// one does until its next frame. A session that has not run a frame yet
    /// draws its first one when it does.
    pub(super) fn present_into(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let presenting = match self.session.as_mut() {
            Some(session) => {
                if session.app.world.get_resource::<Presenter>().is_none() {
                    return Err(PlayError::backend(
                        "this play session was entered without a Game View to present into; \
                         stop and play again to show it",
                    ));
                }
                open(&mut session.app.world, &present, &mut self.frame_slots)?;
                true
            }
            None => false,
        };
        self.present = Some(present);
        self.sync_game_screen();
        if presenting {
            self.redraw()?;
        }
        Ok(())
    }

    /// Draw the world as it is now into the ring, without running the game's
    /// update, so the frame number stays where it is.
    fn redraw(&mut self) -> Result<(), PlayError> {
        let Some(session) = self.session.as_mut().filter(|session| session.frame > 0) else {
            return Ok(());
        };
        let frame = session.frame;
        if let Err(panic) = session.app.run_frame_guarded(FrameExecution::RenderOnly) {
            return Err(self.end_panicked_session(format!(
                "panic redrawing frame {frame}: {}",
                panic.message
            )));
        }
        present_frame(&mut session.app.world)?;
        // The editor reads the new ring once this answers, so the redrawn
        // frame is in it by then, as it is in a ring in memory.
        flush_presented(&session.app.world);
        Ok(())
    }
}

/// Wait until the frames handed to a ring on the GPU are Ready in it.
fn flush_presented(world: &World) {
    let Some(presenter) = world.get_resource::<Presenter>() else {
        return;
    };
    if let Some(slots) = &presenter.slots {
        slots.flush();
    }
}
