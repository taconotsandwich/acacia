//! Play drawn the way the built player draws it. A session that presents runs
//! on the player's own plugin assembly for the project, renders offscreen into
//! a target the size of the Game View, and every step hands its last frame to
//! the ring the editor shows: read back into the ring's memory, or copied on
//! the GPU into the texture of one of its slots.

use std::path::Path;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_editor_play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor_play::{PlayError, PresentTarget, RenderedFrame, SharedFrameSlots};
use acacia_gpu::{GpuDevice, TextureStore, read_texture_rgba8_into};
use acacia_loader::RendererManifest;
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};
use acacia_runtime::PlayerGraphics;

use crate::{gpu, graphics, offscreen_render};
use acacia_editor_runtime::presenter::{PlayAdapter, PlayPresenter};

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

/// Map the ring `present` names and make the game draw into a target of its
/// size, in place of the ring and target the session presented into before.
/// A ring that keeps its frames on the GPU takes the textures in `shared`.
/// A session without graphics leaves the ring alone and does not present.
pub(crate) fn open(
    world: &mut World,
    present: &PresentTarget,
    shared: &mut Option<SharedFrameSlots>,
) -> Result<bool, PlayError> {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return Ok(false);
    };
    let ring = FrameRing::open(&present.ring_path, present.descriptor).map_err(|error| {
        PlayError::backend(format!(
            "failed to open the frame ring at {}: {error}",
            present.ring_path.display()
        ))
    })?;
    let ring = Arc::new(ring);
    let slots = match ring.storage() {
        FrameStorage::Memory => None,
        FrameStorage::Gpu => Some(GpuSlots::import(&gpu, &ring, shared.take())?),
    };
    let previous = world
        .get_resource::<FrameTarget>()
        .map(|target| (target.texture, target.width, target.height));
    let resized = previous.is_none_or(|(_, width, height)| (width, height) != (ring.width(), ring.height()));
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
    Ok(true)
}

/// Hand the frame the last tick drew to a free slot and publish it. With
/// every slot taken the frame is dropped, and the game keeps its own pace
/// while the editor shows the newest frame it has.
pub(crate) fn present_frame(world: &mut World) -> Result<(), PlayError> {
    let Some(_) = world.get_resource::<Presenter>() else {
        return Ok(());
    };
    world
        .get_resource::<FrameTarget>()
        .ok_or_else(|| PlayError::backend("the presenting play session has no frame target to read"))?
        .render_result()
        .map_err(PlayError::backend)?;
    world.resource_mut::<Presenter>().drawn = true;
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
    .map_err(|error| PlayError::backend(format!("failed to read the presented frame back: {error}")))?;
    slot.commit();
    Ok(())
}

/// Write the frame a presenting session last drew to `output`, which is the
/// frame the Game View shows. Play draws at the Game View's size only, so a
/// frame of another size is refused. A session without rendering cannot capture
/// a frame; one entered without a present target answers with nothing.
fn save_presented_frame(
    world: &World,
    width: u32,
    height: u32,
    output: &Path,
) -> Result<Option<RenderedFrame>, PlayError> {
    if world.get_resource::<GpuDevice>().is_none() {
        return Err(PlayError::backend(
            "this project does not enable acacia-rendering, so it has no frame to capture",
        ));
    }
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

/// Wait until the frames handed to a ring on the GPU are Ready in it.
fn flush_presented(world: &World) {
    let Some(presenter) = world.get_resource::<Presenter>() else {
        return;
    };
    if let Some(slots) = &presenter.slots {
        slots.flush();
    }
}

/// Play drawn on the GPU.
struct GpuPresenter;

const GPU_PRESENTER: &'static dyn PlayPresenter = &GpuPresenter;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(GPU_PRESENTER);
}

impl PlayPresenter for GpuPresenter {
    fn renderers(&self, project_root: &Path, packages: &[String]) -> Result<RendererManifest, PlayError> {
        acacia_render::config::compile_project_renderers(project_root, &acacia_asset::ImportTarget::editor(), packages)
            .map_err(|error| PlayError::backend(format!("failed to compile the project's camera renderers: {error}")))
    }

    fn device(&self, project_root: &Path, adapter: PlayAdapter) -> Result<PlayerGraphics, PlayError> {
        let graphics = graphics::graphics_config(project_root, adapter)?;
        Ok(PlayerGraphics::Device {
            device: gpu::create_offscreen_gpu(&graphics)
                .map_err(|error| PlayError::backend(format!("no GPU adapter: {error}")))?,
            shaders: acacia_editor_shaders::editor_shader_library(),
        })
    }

    fn install_device(
        &self,
        app: &mut App,
        project_root: &Path,
        adapter: PlayAdapter,
    ) -> Result<PlayerGraphics, PlayError> {
        graphics::install_play_device(app, project_root, adapter)
    }

    fn open(
        &self,
        world: &mut World,
        present: &PresentTarget,
        shared: &mut Option<SharedFrameSlots>,
    ) -> Result<bool, PlayError> {
        open(world, present, shared)
    }

    fn present(&self, world: &mut World) -> Result<(), PlayError> {
        present_frame(world)
    }

    fn flush(&self, world: &World) {
        flush_presented(world);
    }

    fn save_presented(
        &self,
        world: &World,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<Option<RenderedFrame>, PlayError> {
        save_presented_frame(world, width, height, output)
    }

    fn capture(&self, app: &mut App, width: u32, height: u32, output: &Path) -> Result<RenderedFrame, PlayError> {
        offscreen_render::capture(app, width, height, output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_presenter_present_propagates_missing_frame_target_error() {
        let temp = tempfile::tempdir().unwrap();
        let ring = FrameRing::create(
            &temp.path().join("present.ring"),
            acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap(),
            FrameStorage::Memory,
        )
        .unwrap();
        let mut world = World::new();
        world.insert_resource(Presenter {
            ring: Arc::new(ring),
            slots: None,
            drawn: false,
        });
        let error = GPU_PRESENTER.present(&mut world).unwrap_err();
        assert!(error.to_string().contains("no frame target"), "{error}");
    }
}
