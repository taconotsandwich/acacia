enum SpriteBatchPipeline<'a> {
    Color { pipelines: &'a crate::render_resources::SpritePipelines, lit: bool },
    Motion(&'a motion::MotionDraw),
}

fn submit_sprite_batch(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    batch: std::ops::Range<usize>,
    pipeline: SpriteBatchPipeline<'_>,
) {
    use crate::frame_prep::{SpriteInstanceBuffer, SpritePreparedFrame};
    use crate::render_resources::SpriteRenderResources;
    use crate::view_uniform::SpriteViewBuffer;

    let Some(resources) = world.get_resource::<SpriteRenderResources>() else {
        return;
    };
    let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
        return;
    };
    let Some(prepared) = world.get_resource::<SpritePreparedFrame>() else {
        return;
    };
    let Some(instance_buffer_resource) = world.get_resource::<SpriteInstanceBuffer>() else {
        return;
    };
    let Some(instance_buffer) = instance_buffer_resource.buffer() else {
        return;
    };
    let Some(first) = prepared.sprites.get(batch.start) else {
        return;
    };
    let atlas_index = crate::instance::unpack_atlas_index(first.instance.flags_atlas) as usize;
    let Some(prepared_atlas) = prepared
        .atlases
        .get(atlas_index)
        .filter(|atlas| atlas.asset_id == first.atlas_asset)
        .or_else(|| {
            prepared
                .atlases
                .iter()
                .find(|atlas| atlas.asset_id == first.atlas_asset)
        })
    else {
        return;
    };
    let Ok(atlas_view) = textures.view(prepared_atlas.texture) else {
        return;
    };
    let Ok(atlas_bind_group) = resources.atlas_bind_group(gpu, prepared_atlas.texture, atlas_view)
    else {
        return;
    };

    let lit = match pipeline {
        SpriteBatchPipeline::Color { pipelines, lit } => {
            pass.set_pipeline(pipelines.sprite(prepared_atlas.alpha_mode, lit));
            lit
        }
        SpriteBatchPipeline::Motion(motion) => {
            pass.set_pipeline(&motion.pipeline);
            pass.set_vertex_buffer(2, motion.previous.slice(..));
            pass.set_bind_group(2, &motion.view, &[]);
            false
        }
    };
    pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
    pass.set_vertex_buffer(1, instance_buffer.slice(..));
    pass.set_index_buffer(
        resources.quad_index_buffer.slice(..),
        acacia_rhi::IndexFormat::Uint16,
    );
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, &atlas_bind_group, &[]);

    #[cfg(feature = "lighting-2d")]
    if lit {
        let normal_handle = first
            .normal_texture
            .unwrap_or(resources.default_normal_texture);
        let Ok(normal_view) = textures.view(normal_handle) else {
            return;
        };
        let Ok(normal_bind_group) = resources.normal_bind_group(gpu, normal_handle, normal_view)
        else {
            return;
        };
        pass.set_bind_group(2, &normal_bind_group, &[]);
    }
    #[cfg(not(feature = "lighting-2d"))]
    debug_assert!(!lit);

    pass.draw_indexed(0..6, 0, (batch.start as u32)..(batch.end as u32));
}
