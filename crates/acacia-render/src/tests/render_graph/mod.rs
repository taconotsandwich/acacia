use acacia_app::RenderLayerMask;
use acacia_core::engine::ToScript;
use acacia_core::engine::{MeshRefParts, mesh_ref_from_parts};
use acacia_core::{AssetId, AssetRef, Matrix4x4, MeshRef, Vector4};
use acacia_gpu::{GpuTextureId, TextureFormat};
use acacia_rhi::LoadOp;
use glam::Mat4;

use crate::engine::{
    RenderGraphContextDesc, RhiRenderGraph, buffer_handle_from_raw, buffer_handle_to_raw, make_render_graph_context,
    primitive_topology_from_u8, primitive_topology_to_rhi, render_sort_criteria_from_u8, rhi_graph,
    texture_handle_from_raw, texture_handle_to_raw, unwrap_rhi_graph, wrap_rhi_graph, wrap_rhi_graph_with_history,
};
use crate::error::RenderGraphError;
use crate::material::MaterialPassTag;
use crate::pass::{PassId, PassKind};
use crate::render_graph::{
    BlitDesc, BlurDesc, ClearDesc, ComputeDispatchDesc, DrawMeshDesc, GraphBufferDesc, GraphBufferHandle,
    GraphTextureDesc, GraphTextureHandle, GraphTextureSize, PrimitiveTopology, RenderSortCriteria, RenderStateBlock,
    RendererListDesc,
};
use crate::resource::{ResourceSizing, VirtualResourceDesc};
use crate::script_feature::AcaciaRenderCamera;
use acacia_gpu::engine::{compute_input_from_parts, compute_kernel_from_parts};

mod compute_writes;

/// A compute shader with the handle bits of its field.
struct ShaderBits(u64);

impl acacia_gpu::engine::ComputeShaderRef for ShaderBits {
    fn compute_shader_bits(&self) -> u64 {
        self.0
    }
}

fn graph_with_frame_output() -> crate::RenderGraph {
    let mut rhi = RhiRenderGraph::new(128, 64);
    rhi.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    rhi.set_output("swapchain");
    wrap_rhi_graph(rhi, None)
}

#[test]
fn invalid_and_cross_graph_handles_are_rejected() {
    assert!(!GraphTextureHandle::INVALID.is_valid());
    assert!(!GraphBufferHandle::INVALID.is_valid());
    assert_eq!(texture_handle_to_raw(GraphTextureHandle::INVALID), 0);
    assert_eq!(buffer_handle_to_raw(GraphBufferHandle::INVALID), 0);

    let mut graph_a = graph_with_frame_output();
    let mut graph_b = graph_with_frame_output();

    let tex_a = graph_a
        .create_texture(GraphTextureDesc::new("color_a", TextureFormat::Rgba16Float))
        .unwrap();
    let buf_a = graph_a.create_buffer(GraphBufferDesc::new("buf_a", 256)).unwrap();
    assert!(tex_a.is_valid());
    assert!(buf_a.is_valid());
    assert_eq!(texture_handle_from_raw(texture_handle_to_raw(tex_a)), tex_a);
    assert_eq!(buffer_handle_from_raw(buffer_handle_to_raw(buf_a)), buf_a);

    let cross_tex = graph_b.add_raster_pass("bad_tex", |pass| pass.read_texture(tex_a));
    assert!(matches!(cross_tex, Err(RenderGraphError::InvalidHandle)));

    let cross_buf = graph_b.add_compute_pass("bad_buf", |pass| pass.read_buffer(buf_a));
    assert!(matches!(cross_buf, Err(RenderGraphError::InvalidHandle)));

    let invalid_tex = graph_a.add_raster_pass("invalid_tex", |pass| pass.write_color(GraphTextureHandle::INVALID));
    assert!(matches!(invalid_tex, Err(RenderGraphError::InvalidHandle)));
}

#[test]
fn create_texture_and_buffer_validate_descriptors() {
    let mut graph = graph_with_frame_output();
    let out = graph.frame_output().unwrap();

    assert!(matches!(
        graph.create_texture(GraphTextureDesc::new("   ", TextureFormat::Rgba8Unorm)),
        Err(RenderGraphError::InvalidTargetName { .. })
    ));
    assert!(matches!(
        graph.create_texture(GraphTextureDesc::new("m0", TextureFormat::Rgba8Unorm).with_mip_levels(0)),
        Err(RenderGraphError::InvalidMipLevels { mip_levels: 0 })
    ));
    assert!(matches!(
        graph.create_texture(GraphTextureDesc::new("s3", TextureFormat::Rgba8Unorm).with_sample_count(3)),
        Err(RenderGraphError::InvalidSampleCount { sample_count: 3 })
    ));
    assert!(matches!(
        graph.create_texture(
            GraphTextureDesc::new("msaa_mip", TextureFormat::Rgba8Unorm)
                .with_sample_count(4)
                .with_mip_levels(2)
        ),
        Err(RenderGraphError::InvalidSampleCount { sample_count: 4 })
    ));
    assert!(matches!(
        graph.create_texture(
            GraphTextureDesc::new("zero_fixed", TextureFormat::Rgba8Unorm)
                .with_size(GraphTextureSize::Fixed { width: 0, height: 16 })
        ),
        Err(RenderGraphError::InvalidDimensions { width: 0, height: 16 })
    ));
    assert!(matches!(
        graph.create_texture(
            GraphTextureDesc::new("neg_scale", TextureFormat::Rgba8Unorm)
                .with_size(GraphTextureSize::ViewportRelative { scale: -0.5 })
        ),
        Err(RenderGraphError::InvalidScale { .. })
    ));

    let matched = graph
        .create_texture(
            GraphTextureDesc::new("half_out", TextureFormat::Rgba16Float)
                .with_size(GraphTextureSize::Matching {
                    reference: out,
                    scale: 0.5,
                })
                .with_mip_levels(3)
                .with_clear_color(Some(Vector4::new(0.1, 12.0, 0.3, 1.0))),
        )
        .unwrap();
    assert_eq!(graph.texture("half_out"), Some(matched));
    let id = matched.virtual_id();
    match rhi_graph(&graph).resources[id.0 as usize].desc {
        VirtualResourceDesc::Texture {
            mip_levels,
            sizing: ResourceSizing::Matching { scale, .. },
            default_clear_color: Some(clear),
            ..
        } => {
            assert_eq!(mip_levels, 3);
            assert!((scale - 0.5).abs() < f32::EPSILON);
            assert!((clear.r - 0.1).abs() < 1e-5);
            assert_eq!(clear.g, 12.0, "a clear holds the number it was given");
        }
        _ => panic!("expected texture descriptor"),
    }

    assert!(matches!(
        graph.create_buffer(GraphBufferDesc::new("empty_name", 0)),
        Err(RenderGraphError::InvalidSize { size: 0 })
    ));

    let buf = graph.create_buffer(GraphBufferDesc::new("scratch", 1024)).unwrap();
    assert!(buf.is_valid());
    assert!(matches!(
        rhi_graph(&graph).resources[buf.virtual_id().0 as usize].desc,
        VirtualResourceDesc::Buffer {
            usage: acacia_rhi::BufferUsages::STORAGE,
            size: 1024,
        }
    ));
    assert!(graph.texture("scratch").is_none());
}

#[test]
fn depth_and_color_type_safety_and_clear_values() {
    let mut graph = graph_with_frame_output();
    let color = graph
        .create_texture(GraphTextureDesc::new("hdr", TextureFormat::Rgba16Float))
        .unwrap();
    let depth = graph
        .create_texture(GraphTextureDesc::new("depth", TextureFormat::Depth32Float))
        .unwrap();
    let out = graph.frame_output().unwrap();

    assert_eq!(graph.camera_color(), Some(color));
    assert_eq!(graph.camera_depth(), Some(depth));

    assert!(matches!(
        graph.add_raster_pass("depth_as_color", |pass| pass.write_color(depth)),
        Err(RenderGraphError::IncompatibleTarget { .. })
    ));
    assert!(matches!(
        graph.add_raster_pass("color_as_depth", |pass| pass.write_depth(color)),
        Err(RenderGraphError::IncompatibleTarget { .. })
    ));
    assert!(matches!(
        graph.add_raster_pass("clear_without_color", |pass| {
            pass.clear(ClearDesc::new().with_color(Vector4::ONE))
        }),
        Err(RenderGraphError::IncompatibleTarget { .. })
    ));

    // Rollback check: failed passes leave zero passes behind.
    assert_eq!(rhi_graph(&graph).pass_count(), 0);

    graph
        .add_raster_pass("scene", |pass| {
            pass.write_color_cleared(color, Vector4::new(0.25, 4.0, 0.75, 1.0))?;
            pass.write_depth_cleared(depth, 0.5)?;
            pass.set_global_float("exposure", 1.5)?;
            pass.set_global_vector("tint", Vector4::ONE)?;
            pass.set_global_matrix("mvp", Matrix4x4::IDENTITY)?;
            pass.set_keyword("USE_FOG", true)?;
            Ok(())
        })
        .unwrap();

    graph
        .add_raster_pass("present", |pass| {
            pass.read_texture(color)?;
            pass.write_color(out)?;
            pass.blit(BlitDesc::new(color, out))?;
            Ok(())
        })
        .unwrap();

    let rhi = unwrap_rhi_graph(graph);
    assert_eq!(rhi.pass_count(), 2);
    assert_eq!(rhi.depth_load(PassId(0), depth.virtual_id()), LoadOp::Clear(0.5));
    match rhi.color_load(PassId(0), color.virtual_id()) {
        LoadOp::Clear(c) => {
            assert!((c.r - 0.25).abs() < 1e-5);
            assert_eq!(c.g, 4.0);
        }
        other => panic!("expected color clear, got {other:?}"),
    }
    let compiled = rhi.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 2);
}

#[test]
fn clears_and_tints_refuse_numbers_that_are_not_finite() {
    let mut graph = graph_with_frame_output();
    let color = graph
        .create_texture(GraphTextureDesc::new("hdr", TextureFormat::Rgba16Float))
        .unwrap();
    let out = graph.frame_output().unwrap();
    for bad in [
        Vector4::new(f32::NAN, 0.0, 0.0, 1.0),
        Vector4::new(0.0, 0.0, 0.0, f32::INFINITY),
    ] {
        assert_eq!(
            graph.create_texture(GraphTextureDesc::new("bad", TextureFormat::Rgba16Float).with_clear_color(Some(bad))),
            Err(RenderGraphError::InvalidColor)
        );
        assert_eq!(
            graph.add_raster_pass("cleared", |pass| pass.write_color_cleared(color, bad)),
            Err(RenderGraphError::InvalidColor)
        );
        assert_eq!(
            graph.add_raster_pass("clear", |pass| {
                pass.write_color(color)?;
                pass.clear(ClearDesc::new().with_color(bad))
            }),
            Err(RenderGraphError::InvalidColor)
        );
        assert_eq!(
            graph.add_raster_pass("tint", |pass| pass.blit(BlitDesc::new(color, out).with_tint(bad))),
            Err(RenderGraphError::InvalidColor)
        );
    }
}

#[test]
fn a_mesh_draw_needs_a_mesh_and_a_material() {
    let mut graph = graph_with_frame_output();
    let mesh = mesh_ref_from_parts(MeshRefParts::Asset(AssetId::new()));
    let material = AssetRef::new(AssetId::new());
    for (mesh, material, expected) in [
        (MeshRef::nil(), material, Err(RenderGraphError::InvalidHandle)),
        (mesh, AssetRef::nil(), Err(RenderGraphError::InvalidHandle)),
        (mesh, material, Ok(())),
    ] {
        let desc = DrawMeshDesc::new(mesh, material, Matrix4x4::IDENTITY);
        assert_eq!(graph.add_raster_pass("draw", |pass| pass.draw_mesh(desc)), expected);
    }
}

#[test]
fn a_compute_pass_sets_inputs_of_the_shaders_it_dispatches_alone() {
    let mut graph = graph_with_frame_output();
    let dispatch =
        |shader| ComputeDispatchDesc::new(&ShaderBits(shader), compute_kernel_from_parts(shader, 0), 1, 1, 1);
    let set_input_of = |graph: &mut crate::RenderGraph, shader| {
        graph.add_compute_pass("simulate", |pass| {
            pass.set_global_vector(compute_input_from_parts(shader, 0), Vector4::ONE)?;
            pass.dispatch(dispatch(7))?;
            pass.dispatch(dispatch(8))
        })
    };
    assert_eq!(set_input_of(&mut graph, 7), Ok(()));
    assert_eq!(set_input_of(&mut graph, 8), Ok(()));
    assert_eq!(set_input_of(&mut graph, 9), Err(RenderGraphError::ForeignInput));
}

#[test]
fn blur_lowers_to_two_passes_and_publishes_scene_color() {
    let mut graph = graph_with_frame_output();
    let hdr = graph
        .create_texture(GraphTextureDesc::new("hdr", TextureFormat::Rgba16Float))
        .unwrap();
    let blurred = graph
        .create_texture(GraphTextureDesc::new("hdr_blur", TextureFormat::Rgba16Float))
        .unwrap();
    let out = graph.frame_output().unwrap();

    graph
        .add_raster_pass("scene", |pass| pass.write_color_cleared(hdr, Vector4::UNIT_W))
        .unwrap();

    assert!(matches!(
        graph.add_raster_pass("bad_blur_sigma", |pass| pass.blur(BlurDesc::new(hdr, blurred, 0.0))),
        Err(RenderGraphError::InvalidSigma { .. })
    ));
    assert!(matches!(
        graph.add_raster_pass("same_src_dst", |pass| pass.blur(BlurDesc::new(hdr, hdr, 2.0))),
        Err(RenderGraphError::SameSourceAndDestination { .. })
    ));

    graph
        .add_raster_pass("blur_hdr", |pass| pass.blur(BlurDesc::new(hdr, blurred, 2.5)))
        .unwrap();
    graph.publish_scene_color(blurred).unwrap();
    assert_eq!(graph.camera_color(), Some(blurred));

    graph
        .add_raster_pass("present", |pass| pass.blit(BlitDesc::new(blurred, out)))
        .unwrap();

    let rhi = unwrap_rhi_graph(graph);
    assert_eq!(rhi.pass_count(), 4);
    assert_eq!(rhi.pass(1).unwrap().name(), "blur_hdr_h");
    assert_eq!(rhi.pass(2).unwrap().name(), "blur_hdr_v");
    let compiled = rhi.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 4);
}

#[test]
fn history_and_imports_and_compute_pass_compile() {
    let mut rhi = RhiRenderGraph::new(64, 64);
    rhi.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    rhi.set_output("swapchain");
    let mut graph = wrap_rhi_graph_with_history(rhi, vec![("prev_frame".into(), GpuTextureId::PLACEHOLDER)]);

    assert_eq!(graph.read_history("missing").unwrap(), None);
    let prev = graph.read_history("prev_frame").unwrap().unwrap();
    let prev_again = graph.read_history("prev_frame").unwrap().unwrap();
    assert_eq!(prev, prev_again);

    let curr = graph
        .create_texture(GraphTextureDesc::new("curr_frame", TextureFormat::Rgba16Float))
        .unwrap();
    graph.keep_history("prev_frame", curr).unwrap();

    let ext_tex = crate::engine::render_graph_import_texture(&mut graph, "external_rt", 42).unwrap();
    let ext_buf = crate::engine::render_graph_import_buffer(&mut graph, "external_cb", 99).unwrap();
    let out = graph.frame_output().unwrap();

    assert!(matches!(
        graph.keep_history("cannot_keep_import", ext_tex),
        Err(RenderGraphError::IncompatibleTarget { .. })
    ));

    graph
        .add_compute_pass("temporal_mix", |pass| {
            pass.read_texture(prev)?;
            pass.read_texture(ext_tex)?;
            pass.write_texture(curr)?;
            pass.read_buffer(ext_buf)?;
            pass.set_global_texture(compute_input_from_parts(7, 0), prev)?;
            pass.set_global_float(compute_input_from_parts(7, 1), 0.9)?;
            pass.dispatch(ComputeDispatchDesc::new(
                &ShaderBits(7),
                compute_kernel_from_parts(7, 0),
                8,
                8,
                1,
            ))?;
            Ok(())
        })
        .unwrap();

    graph
        .add_raster_pass("present", |pass| {
            pass.read_texture(curr)?;
            pass.write_color(out)?;
            pass.blit(BlitDesc::new(curr, out))?;
            Ok(())
        })
        .unwrap();

    let rhi = unwrap_rhi_graph(graph);
    assert_eq!(rhi.pass(0).unwrap().kind(), PassKind::Compute);
    let compiled = rhi.compile().unwrap();
    assert_eq!(compiled.pass_order.len(), 2);
}

#[test]
fn descriptors_context_and_engine_conversions() {
    let state = RenderStateBlock::new()
        .with_depth_test(true)
        .with_depth_write(false)
        .with_double_sided(true)
        .with_color_write(true)
        .with_depth_bias(2)
        .with_depth_bias_slope_scale(1.5)
        .with_stencil_reference(7);
    assert_eq!(state.depth_test(), Some(true));
    assert_eq!(state.depth_write(), Some(false));
    assert_eq!(state.double_sided(), Some(true));
    assert_eq!(state.color_write(), Some(true));
    assert_eq!(state.depth_bias(), Some(2));
    assert_eq!(state.depth_bias_slope_scale(), Some(1.5));
    assert_eq!(state.stencil_reference(), Some(7));

    let list = RendererListDesc::new(MaterialPassTag::OPAQUE)
        .with_sort_criteria(RenderSortCriteria::FrontToBack)
        .with_culling_mask(RenderLayerMask::new(0b101))
        .with_override_material(AssetRef::new(AssetId::new()))
        .with_override_material_pass_index(1)
        .with_override_state(state)
        .with_view_matrix(Matrix4x4::IDENTITY)
        .with_projection_matrix(Matrix4x4::IDENTITY);
    assert_eq!(list.pass_tag(), &MaterialPassTag::OPAQUE);
    assert_eq!(list.sort_criteria(), RenderSortCriteria::FrontToBack);
    assert_eq!(list.culling_mask(), Some(RenderLayerMask::new(0b101)));
    assert_eq!(list.override_material_pass_index(), 1);

    let mesh = mesh_ref_from_parts(MeshRefParts::Runtime(1 << 32));
    let material = AssetRef::new(AssetId::new());
    let draw = DrawMeshDesc::new(mesh, material, Matrix4x4::IDENTITY)
        .with_submesh_index(2)
        .with_pass_index(1)
        .with_instance_count(4)
        .with_topology(PrimitiveTopology::LineList);
    assert_eq!(draw.mesh(), mesh);
    assert_eq!(draw.material(), material);
    assert_eq!(draw.submesh_index(), 2);
    assert_eq!(draw.pass_index(), 1);
    assert_eq!(draw.instance_count(), 4);
    assert_eq!(draw.topology(), PrimitiveTopology::LineList);

    for (code, topo) in [
        (0, PrimitiveTopology::default()),
        (0, PrimitiveTopology::TriangleList),
        (1, PrimitiveTopology::TriangleStrip),
        (2, PrimitiveTopology::LineList),
        (3, PrimitiveTopology::LineStrip),
        (4, PrimitiveTopology::PointList),
    ] {
        assert_eq!(primitive_topology_from_u8(code), Some(topo));
        assert_eq!(topo as u8, code);
        let _ = primitive_topology_to_rhi(topo);
    }
    assert_eq!(primitive_topology_from_u8(5), None);

    for (code, criteria) in [
        (0, RenderSortCriteria::default()),
        (0, RenderSortCriteria::CommonOpaque),
        (1, RenderSortCriteria::CommonTransparent),
        (2, RenderSortCriteria::FrontToBack),
        (3, RenderSortCriteria::BackToFront),
        (4, RenderSortCriteria::None),
    ] {
        assert_eq!(criteria as u8, code);
        assert_eq!(render_sort_criteria_from_u8(code), Some(criteria));
    }
    assert_eq!(render_sort_criteria_from_u8(5), None);

    let cam = AcaciaRenderCamera::new(640, 360);
    let ctx = make_render_graph_context(
        RenderGraphContextDesc {
            camera: Some(cam.clone()),
            frame_index: 5,
            history_valid: true,
            previous_view_projection: Some(Mat4::IDENTITY),
            view_projection: Some(Mat4::IDENTITY),
            render_width: 640,
            render_height: 360,
            sample_count: 4,
        },
        None,
    );
    assert_eq!(ctx.camera(), Some(&cam));
    assert_eq!(ctx.frame_index(), 5);
    assert!(ctx.history_valid());
    assert_eq!(ctx.previous_view_projection(), Some(Mat4::IDENTITY).to_script());
    assert_eq!(ctx.view_projection(), Some(Mat4::IDENTITY).to_script());
    assert_eq!(ctx.render_width(), 640);
    assert_eq!(ctx.render_height(), 360);
    assert_eq!(ctx.sample_count(), 4);
}

#[test]
fn a_compute_dispatch_takes_a_kernel_of_its_own_shader_and_positive_groups() {
    let mut graph = graph_with_frame_output();
    let own = compute_kernel_from_parts(7, 1);
    let desc = ComputeDispatchDesc::new(&ShaderBits(7), own, 1, 2, 3);
    assert_eq!(crate::engine::compute_dispatch_shader_bits(&desc), 7);
    assert_eq!(desc.kernel(), own);
    let cases = [
        (desc.clone(), Ok(())),
        (
            ComputeDispatchDesc::new(&ShaderBits(8), own, 1, 1, 1),
            Err(RenderGraphError::ForeignKernel),
        ),
        (
            ComputeDispatchDesc::new(&ShaderBits(0), compute_kernel_from_parts(0, 0), 1, 1, 1),
            Err(RenderGraphError::InvalidHandle),
        ),
        (
            desc.with_groups_y(0),
            Err(RenderGraphError::InvalidWorkgroups { x: 1, y: 0, z: 3 }),
        ),
    ];
    for (desc, expected) in cases {
        let groups = [desc.groups_x(), desc.groups_y(), desc.groups_z()];
        let shader = crate::engine::compute_dispatch_shader_bits(&desc);
        assert_eq!(
            crate::engine::compute_dispatch_from_bits(shader, desc.kernel(), groups).map(|_| ()),
            expected
        );
        graph
            .add_compute_pass("check", |pass| {
                assert_eq!(pass.dispatch(desc), expected);
                Ok(())
            })
            .unwrap();
    }
}
