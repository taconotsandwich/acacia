use acacia_gpu::{read_texture_rgba8, GpuDevice, TextureStore};
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};
use acacia_test::{FailureKind, TestFailure};

pub fn install(world: &mut acacia_ecs::World, width: u32, height: u32) -> Result<(), TestFailure> {
    let target = {
        let gpu = world
            .get_resource::<GpuDevice>()
            .ok_or_else(|| failure("no GPU adapter is available for the test"))?
            .clone();
        let textures = world
            .get_resource_mut::<TextureStore>()
            .ok_or_else(|| failure("render texture store is missing"))?;
        FrameTargetDescriptor::game_view(width, height)
            .with_debug_readback()
            .create(&gpu, textures)
    };
    world.insert_resource(target);
    Ok(())
}

pub async fn capture(
    world: &acacia_ecs::World,
    frame: u64,
) -> Result<image::RgbaImage, TestFailure> {
    let capability = failure;
    if frame == 0 {
        return Err(TestFailure::assertion(
            "wait for a rendered frame before capturing",
        ));
    }
    let gpu = world
        .get_resource::<GpuDevice>()
        .ok_or_else(|| capability("the live test has no GPU"))?;
    let target = world
        .get_resource::<FrameTarget>()
        .ok_or_else(|| capability("the live test has no capture target"))?;
    let textures = world
        .get_resource::<TextureStore>()
        .ok_or_else(|| capability("the live test has no texture store"))?;
    let texture = textures
        .texture(target.texture)
        .map_err(|error| TestFailure::new(FailureKind::Infrastructure, error.to_string()))?;
    let pixels = read_texture_rgba8(&gpu, texture, target.width, target.height).await;
    image::RgbaImage::from_raw(target.width, target.height, pixels).ok_or_else(|| {
        TestFailure::new(
            FailureKind::Infrastructure,
            "live render readback size mismatch",
        )
    })
}
fn failure(message: impl Into<String>) -> TestFailure {
    TestFailure::new(FailureKind::Capability, message)
}
