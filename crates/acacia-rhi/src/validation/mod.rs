mod common;
mod compute;
mod pass;
mod resolver;
mod submission;
mod transfer;

mod binding {
    mod group;
    mod layout;

    pub use group::{
        ensure_unique_bindings, validate_bind_group_shape, validate_buffer_binding,
        validate_sampler_binding, validate_texture_binding,
    };
    pub use layout::{validate_bind_group_layout, validate_layout_entry};
}

mod pipeline {
    mod compute;
    mod layout;
    mod render;
    mod shader;

    pub use compute::validate_compute_workgroup;
    pub use layout::validate_pipeline_layouts;
    pub use render::{validate_multiview, validate_render_pipeline};
    pub use shader::validate_stage_binding_limits;

    #[cfg(test)]
    pub(crate) use render::{
        add_attribute_count, add_color_attachment_bytes, validate_dual_source_blending,
    };
}

mod render {
    mod attachments;
    mod commands;
    mod draw;
    mod state;

    pub use attachments::{ResolvedRenderPassAttachments, validate_render_pass_attachments};
    pub(super) use commands::validate_render;
}

mod resource {
    mod buffer;
    mod query;
    mod sampler;
    mod texture;
    mod view;

    pub use buffer::validate_buffer_descriptor;
    pub use query::validate_query_set_descriptor;
    pub use sampler::validate_sampler_descriptor;
    pub use texture::validate_texture_descriptor;
    pub use view::{ValidatedTextureView, validate_texture_view};
}

pub use binding::{
    ensure_unique_bindings, validate_bind_group_layout, validate_bind_group_shape,
    validate_buffer_binding, validate_layout_entry, validate_sampler_binding,
    validate_texture_binding,
};
pub use pipeline::{
    validate_compute_workgroup, validate_multiview, validate_pipeline_layouts,
    validate_render_pipeline, validate_stage_binding_limits,
};
pub use render::{ResolvedRenderPassAttachments, validate_render_pass_attachments};
pub use resolver::{
    BoundBufferSizes, DynamicBinding, ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer,
    ResolvedComputePipeline, ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler,
    ResolvedTexture, ResolvedTextureView, ShaderBindingRequirement, TextureSubresourceRange,
    ValidationResolver,
};
pub use resource::{
    ValidatedTextureView, validate_buffer_descriptor, validate_query_set_descriptor,
    validate_sampler_descriptor, validate_texture_descriptor, validate_texture_view,
};
pub use transfer::{buffer_copy_ranges_overlap, texture_copy_regions_overlap};

#[cfg(test)]
pub(crate) use pipeline::{
    add_attribute_count, add_color_attachment_bytes, validate_dual_source_blending,
};

#[cfg(test)]
#[path = "../tests/validation/binding/mod.rs"]
mod binding_tests;
#[cfg(test)]
#[path = "../tests/validation/command_support/mod.rs"]
mod command_test_support;
#[cfg(test)]
#[path = "../tests/validation/pass_bindings/mod.rs"]
mod pass_binding_tests;
#[cfg(test)]
#[path = "../tests/validation/pass_buffers/mod.rs"]
mod pass_buffer_tests;
#[cfg(test)]
#[path = "../tests/validation/pass/mod.rs"]
mod pass_tests;
#[cfg(test)]
#[path = "../tests/validation/pipeline/mod.rs"]
mod pipeline_tests;
#[cfg(test)]
#[path = "../tests/validation/render_commands/mod.rs"]
mod render_command_tests;
#[cfg(test)]
#[path = "../tests/validation/resolver/mod.rs"]
mod resolver_tests;
#[cfg(test)]
#[path = "../tests/validation/resource/mod.rs"]
mod resource_tests;
#[cfg(test)]
#[path = "../tests/validation/support/mod.rs"]
mod test_support;
#[cfg(test)]
#[path = "../tests/validation/transfer/mod.rs"]
mod transfer_tests;
