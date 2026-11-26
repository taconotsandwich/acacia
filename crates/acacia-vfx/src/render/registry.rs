#[derive(Clone, Copy)]
pub struct VfxViewCamera {
    pub position: Vec3,
    pub facing: Vec3,
    pub mask: u32,
    pub depth_view_projection: Option<glam::Mat4>,
}

#[derive(Clone, Copy)]
pub struct VfxViewDescriptor {
    pub camera: fn(&World) -> VfxViewCamera,
    pub uniform: fn(&World) -> Option<VfxViewUniform>,
    pub output_rect: fn(&World, acacia_render::CameraViewportPixels, u32, u32)
        -> Option<acacia_render::CameraViewportPixels>,
    pub emitter_position: fn(&World, Entity) -> Vec3,
    pub prepare_draw_order: fn(&mut World),
}

#[derive(Clone, Copy)]
struct RegisteredVfxView {
    dimension: ParticleDimension,
    descriptor: VfxViewDescriptor,
    stage: fn(&World, &mut VfxInstancePrepScratch, &mut CompiledEffectCache, &RegisteredVfxView),
    textures: fn(&World, &mut Vec<AssetId>),
}

#[derive(Clone, Default)]
pub struct VfxViewRegistry {
    entries: Vec<RegisteredVfxView>,
}

impl Resource for VfxViewRegistry {}

pub fn register_vfx_view<C: ParticleSystemComponent, G: ParticleSystemComponent<Vec = C::Vec>>(
    world: &mut World,
    descriptor: VfxViewDescriptor,
) {
    assert_eq!(C::BACKEND, crate::ParticleBackend::Cpu);
    assert_eq!(G::BACKEND, crate::ParticleBackend::Gpu);
    if world.get_resource::<VfxViewRegistry>().is_none() {
        world.insert_resource(VfxViewRegistry::default());
    }
    let dimension = C::Vec::DIMENSION;
    let entry = RegisteredVfxView {
        dimension,
        descriptor,
        stage: stage_view::<C>,
        textures: collect_view_texture_ids::<C, G>,
    };
    let registry = world.resource_mut::<VfxViewRegistry>();
    if let Some(existing) = registry.entries.iter_mut().find(|entry| entry.dimension == dimension) {
        *existing = entry;
    } else {
        registry.entries.push(entry);
        registry.entries.sort_by_key(|entry| std::cmp::Reverse(entry.dimension));
    }
}

fn stage_view<C: ParticleSystemComponent>(
    world: &World,
    scratch: &mut VfxInstancePrepScratch,
    cache: &mut CompiledEffectCache,
    view: &RegisteredVfxView,
) {
    let camera = (view.descriptor.camera)(world);
    stage_emitters::<C>(world, scratch, cache, camera, view.descriptor.emitter_position);
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    stage_gpu_draws(world, scratch, &GpuStageView {
        dimension: view.dimension,
        camera: camera.position,
        mask: camera.mask,
    });
}

fn collect_view_texture_ids<C: ParticleSystemComponent, G: ParticleSystemComponent>(
    world: &World,
    out: &mut Vec<AssetId>,
) {
    collect_system_texture_ids::<C>(world, out);
    collect_system_texture_ids::<G>(world, out);
}

pub(crate) fn vfx_view_camera(world: &World, dimension: ParticleDimension) -> Option<VfxViewCamera> {
    let descriptor = world.get_resource::<VfxViewRegistry>()?.entries.iter()
        .find(|entry| entry.dimension == dimension)?.descriptor;
    Some((descriptor.camera)(world))
}
