use acacia_ecs::Resource;
use acacia_gpu::BufferHandle;

/// The frame's shared light array, uploaded by material preparation and read
/// by surfaces and participating media. This refers to the same GPU buffer;
/// it does not own a second light list or upload path.
#[derive(Clone, Copy)]
pub struct SceneLightBuffer(pub BufferHandle);

impl Resource for SceneLightBuffer {}
