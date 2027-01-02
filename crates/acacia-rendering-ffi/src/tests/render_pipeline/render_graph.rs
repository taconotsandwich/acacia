use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::{GpuTextureId, TextureFormat};
use acacia_render::config::{RenderFeatureConstructorRegistry, assemble_default_renderers};
use acacia_render::engine::{
    RenderGraphContextDesc, RhiRenderGraph, make_render_graph_context, render_graph_error_code, unwrap_rhi_graph,
    wrap_rhi_graph, wrap_rhi_graph_with_history,
};
use acacia_render::{
    AcaciaRenderCamera, AcaciaRenderer, CameraClearMode, CameraSourceKind, CameraViewport, RenderGraphError,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::Mat4;

use super::*;

#[test]
fn render_graph_exports_reject_calls_outside_active_scope() {
    let mut handle = 0_u64;
    assert_eq!(
        acacia_render_graph_camera_color(Out::from(&mut handle)),
        StatusCode::NotReady
    );
    assert_eq!(
        acacia_render_graph_camera_depth(Out::from(&mut handle)),
        StatusCode::NotReady
    );
    assert_eq!(
        acacia_render_graph_camera_ldr(Out::from(&mut handle)),
        StatusCode::NotReady
    );
    assert_eq!(
        acacia_render_graph_frame_output(Out::from(&mut handle)),
        StatusCode::NotReady
    );
    assert_eq!(acacia_render_graph_publish_scene_color(1), StatusCode::NotReady);
    assert_eq!(acacia_raster_pass_end(), StatusCode::NotReady);
    assert_eq!(acacia_compute_pass_end(), StatusCode::NotReady);
    assert_eq!(acacia_raster_pass_read_texture(1), StatusCode::NotReady);
    assert_eq!(acacia_compute_pass_read_texture(1), StatusCode::NotReady);
    acacia_raster_pass_abort();
    acacia_compute_pass_abort();
}

#[test]
fn render_graph_context_and_resource_exports_round_trip() {
    let mut rhi = RhiRenderGraph::new(320, 180);
    rhi.import_texture("hdr", GpuTextureId::PLACEHOLDER);
    rhi.import_texture("depth", GpuTextureId::PLACEHOLDER);
    rhi.import_texture("ldr", GpuTextureId::PLACEHOLDER);
    rhi.import_texture("frame_target", GpuTextureId::PLACEHOLDER);
    rhi.set_output("frame_target");

    let mut graph = wrap_rhi_graph_with_history(rhi, vec![("prev_color".to_owned(), GpuTextureId::PLACEHOLDER)]);
    let renderer_id = AssetId::new();
    let entity = Entity::new(42, 7);
    let view_proj = Mat4::from_scale(glam::Vec3::new(2.0, 3.0, 4.0));
    let prev_vp = Mat4::from_translation(glam::Vec3::new(1.0, 2.0, 3.0));
    let camera = AcaciaRenderCamera::new(320, 180)
        .with_entity(Some(entity))
        .with_kind(Some(CameraSourceKind::Camera3D))
        .with_is_main(true)
        .with_viewport(CameraViewport {
            x: 0.1,
            y: 0.2,
            width: 0.5,
            height: 0.6,
        })
        .with_culling_mask(0x00FF.into())
        .with_is_capture(true)
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_renderer(Some(renderer_id));
    let ctx = make_render_graph_context(
        RenderGraphContextDesc {
            camera: Some(camera),
            frame_index: 9,
            history_valid: true,
            previous_view_projection: Some(prev_vp),
            view_projection: Some(view_proj),
            render_width: 320,
            render_height: 180,
            sample_count: 4,
        },
        None,
    );

    enter_render_graph(&mut graph, &ctx, || {
        let (mut frame_index, mut width, mut height, mut samples, mut flags) = (0, 0, 0, 0, 0);
        assert_eq!(
            acacia_render_graph_context_get_info(
                Out::from(&mut frame_index),
                Out::from(&mut width),
                Out::from(&mut height),
                Out::from(&mut samples),
                Out::from(&mut flags),
            ),
            StatusCode::Ok
        );
        assert_eq!((frame_index, width, height, samples), (9, 320, 180, 4));
        assert_eq!(flags, 0b1111);

        let mut vp_out = [0.0_f32; 16];
        let mut prev_out = [0.0_f32; 16];
        let mat_status = acacia_render_graph_context_get_matrices(Out::from(&mut vp_out), Out::from(&mut prev_out));
        assert_eq!(mat_status, StatusCode::Ok);
        assert_eq!(Mat4::from_cols_array(&vp_out), view_proj);
        assert_eq!(Mat4::from_cols_array(&prev_out), prev_vp);

        let (mut out_entity, mut out_kind, mut out_w, mut out_h, mut out_mask, mut out_clear, mut out_cam_flags) =
            (0, 0, 0, 0, 0, 0, 0);
        let mut out_viewport = [0.0_f32; 4];
        let mut out_renderer = [0_u8; 16];
        let cam_status = acacia_render_graph_context_get_camera(
            Out::from(&mut out_entity),
            Out::from(&mut out_kind),
            Out::from(&mut out_w),
            Out::from(&mut out_h),
            Out::from(&mut out_mask),
            Out::from(&mut out_clear),
            Out::from(&mut out_cam_flags),
            Out::from(&mut out_viewport),
            Out::from(&mut out_renderer),
        );
        assert_eq!(cam_status, StatusCode::Ok);
        assert_eq!(out_entity, 42_u64 | (7_u64 << 32));
        assert_eq!(out_kind, 0);
        assert_eq!((out_w, out_h, out_mask, out_clear), (320, 180, 0x00FF, 1));
        assert_eq!(out_cam_flags, 0b1111);
        assert_eq!(out_viewport, [0.1, 0.2, 0.5, 0.6]);
        assert_eq!(out_renderer, *acacia_core::engine::asset_id_as_bytes(&renderer_id));

        let (status, color) = out_value(|out| acacia_render_graph_camera_color(out));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(color, 0);

        let (status, depth) = out_value(|out| acacia_render_graph_camera_depth(out));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(depth, 0);

        let (status, ldr) = out_value(|out| acacia_render_graph_camera_ldr(out));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(ldr, 0);

        let (status, output) = out_value(|out| acacia_render_graph_frame_output(out));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(output, 0);

        let hist_name = b"prev_color";
        let (status, hist) = out_value(|out| {
            // SAFETY: valid UTF-8 byte slice.
            unsafe { acacia_render_graph_read_history(hist_name.as_ptr(), hist_name.len() as i32, out) }
        });
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(hist, 0);

        let tex_name = b"temp_rgba";
        let (status, temp_tex) = out_value(|out| {
            // SAFETY: valid UTF-8 byte slice.
            unsafe {
                acacia_render_graph_create_texture(
                    tex_name.as_ptr(),
                    tex_name.len() as i32,
                    TextureFormat::Rgba16Float as u8,
                    3,
                    1.0,
                    0,
                    64,
                    64,
                    1,
                    1,
                    0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    out,
                )
            }
        });
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(temp_tex, 0);

        let buf_name = b"temp_buf";
        let (status, temp_buf) = out_value(|out| {
            // SAFETY: valid UTF-8 byte slice.
            unsafe { acacia_render_graph_create_buffer(buf_name.as_ptr(), buf_name.len() as i32, 256, out) }
        });
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(temp_buf, 0);

        let ext_name = b"imported_rt";
        let (status, ext_tex) = out_value(|out| {
            // SAFETY: valid UTF-8 byte slice.
            unsafe { acacia_render_graph_import_texture(ext_name.as_ptr(), ext_name.len() as i32, 42, out) }
        });
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(ext_tex, 0);
        let (zero_status, _) = out_value(|out| {
            // SAFETY: valid UTF-8 byte slice.
            unsafe { acacia_render_graph_import_texture(b"zero_rt".as_ptr(), 7, 0, out) }
        });
        assert_eq!(zero_status, StatusCode::InvalidHandle);
        let (blank_status, _) = out_value(|out| {
            // SAFETY: valid UTF-8 byte slice.
            unsafe { acacia_render_graph_import_texture(b"   ".as_ptr(), 3, 42, out) }
        });
        assert_eq!(blank_status, StatusCode::InvalidArgument);

        // SAFETY: valid UTF-8 byte slice.
        let keep_status = unsafe { acacia_render_graph_keep_history(b"saved_temp".as_ptr(), 10, temp_tex) };
        assert_eq!(keep_status, StatusCode::Ok);
        assert_eq!(acacia_render_graph_publish_scene_color(temp_tex), StatusCode::Ok);
        let (status, new_color) = out_value(|out| acacia_render_graph_camera_color(out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(new_color, temp_tex);

        // Raster pass: blit + draw_renderer_list + draw_mesh + globals/keywords.
        // SAFETY: valid UTF-8 byte slices and fixed-size arrays.
        unsafe {
            assert_eq!(acacia_raster_pass_begin(b"custom_raster".as_ptr(), 13), StatusCode::Ok);
            assert_eq!(acacia_raster_pass_read_texture(hist), StatusCode::Ok);
            assert_eq!(
                acacia_raster_pass_write_color_cleared(temp_tex, 0.1, 12.0, 0.3, 1.0),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_raster_pass_write_color_cleared(temp_tex, 0.1, f32::NAN, 0.3, 1.0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_render_graph_last_error_code(),
                render_graph_error_code(&RenderGraphError::InvalidColor) as i32
            );
            assert_eq!(acacia_raster_pass_read_buffer(temp_buf), StatusCode::Ok);
            assert_eq!(
                acacia_raster_pass_set_global_float(b"u_time".as_ptr(), 6, 1.5),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_raster_pass_set_global_vector(b"u_tint".as_ptr(), 6, 1.0, 0.5, 0.25, 1.0),
                StatusCode::Ok
            );
            let mat = Mat4::IDENTITY.to_cols_array();
            assert_eq!(
                acacia_raster_pass_set_global_matrix(b"u_mat".as_ptr(), 5, mat.as_ptr()),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_raster_pass_set_global_matrix(b"u_mat".as_ptr(), 5, mat.as_ptr().wrapping_byte_add(1)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_raster_pass_set_global_texture(b"u_tex".as_ptr(), 5, color),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_raster_pass_set_keyword(b"USE_OUTLINE".as_ptr(), 11, 1),
                StatusCode::Ok
            );
            assert_eq!(acacia_raster_pass_allow_pass_culling(0), StatusCode::Ok);
            assert_eq!(
                acacia_raster_pass_blit(color, temp_tex, 1.0, 1.0, 1.0, 1.0, std::ptr::null(), 0),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_raster_pass_draw_renderer_list(
                    b"opaque".as_ptr(),
                    6,
                    0,
                    1,
                    0xFF,
                    std::ptr::null(),
                    0,
                    0b11,
                    0b10,
                    0,
                    0.0,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    u32::MAX,
                ),
                StatusCode::Ok
            );
            let culled_entities = [u64::from(42_u32) | (u64::from(1_u32) << 32)];
            assert_eq!(
                acacia_raster_pass_draw_renderer_list(
                    b"opaque".as_ptr(),
                    6,
                    0,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0.0,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                    culled_entities.as_ptr(),
                    culled_entities.len() as i32,
                    0x0F,
                ),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_raster_pass_draw_renderer_list(
                    b"opaque".as_ptr(),
                    6,
                    0,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0.0,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                    std::ptr::null(),
                    1,
                    0x0F,
                ),
                StatusCode::InvalidArgument
            );
            let mesh_id = AssetId::new();
            let mat_id = AssetId::new();
            let runtime_mesh = 1_u64 << 32;
            let draw_mesh = |kind, handle, mesh_id: *const u8, material: *const u8| {
                acacia_raster_pass_draw_mesh(kind, handle, mesh_id, material, mat.as_ptr(), 0, 0, 2, 0)
            };
            let mesh_bytes = acacia_core::engine::asset_id_as_bytes(&mesh_id).as_ptr();
            let material_bytes = acacia_core::engine::asset_id_as_bytes(&mat_id).as_ptr();
            let none = std::ptr::null();
            assert_eq!(draw_mesh(1, 0, mesh_bytes, material_bytes), StatusCode::Ok);
            assert_eq!(draw_mesh(2, runtime_mesh, none, material_bytes), StatusCode::Ok);
            assert_eq!(draw_mesh(0, 0, none, material_bytes), StatusCode::InvalidHandle);
            assert_eq!(draw_mesh(1, 0, mesh_bytes, none), StatusCode::InvalidHandle);
            assert_eq!(draw_mesh(2, 0, none, material_bytes), StatusCode::InvalidArgument);
            assert_eq!(draw_mesh(9, 0, none, material_bytes), StatusCode::InvalidArgument);
            assert_eq!(acacia_raster_pass_end(), StatusCode::Ok);

            // Compute pass: dispatch + buffer write + rollback on abort.
            assert_eq!(
                acacia_compute_pass_begin(b"custom_compute".as_ptr(), 14),
                StatusCode::Ok
            );
            assert_eq!(acacia_compute_pass_read_texture(temp_tex), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_write_buffer(temp_buf), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_allow_pass_culling(0), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_set_global_float(77, 0, 1.5), StatusCode::Ok);
            assert_eq!(
                acacia_compute_pass_set_global_float(77, 0, f32::NAN),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_compute_pass_set_global_vector(77, 1, 1.0, 0.5, 0.25, 1.0),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_compute_pass_set_global_matrix(77, 2, mat.as_ptr()),
                StatusCode::Ok
            );
            assert_eq!(acacia_compute_pass_set_global_texture(77, 3, temp_tex), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_dispatch(77, 77, 0, 4, 2, 1), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_end(), StatusCode::Ok);

            // An input of a shader that the pass does not dispatch.
            assert_eq!(acacia_compute_pass_begin(b"foreign_input".as_ptr(), 13), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_set_global_float(78, 0, 1.5), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_dispatch(77, 77, 0, 4, 2, 1), StatusCode::Ok);
            assert_eq!(acacia_compute_pass_end(), StatusCode::InvalidArgument);
            assert_eq!(
                acacia_render_graph_last_error_code(),
                render_graph_error_code(&RenderGraphError::ForeignInput) as i32
            );

            // Invalid handle records exact RenderGraphError code.
            assert_eq!(acacia_raster_pass_begin(b"bad_pass".as_ptr(), 8), StatusCode::Ok);
            assert_eq!(acacia_raster_pass_read_texture(0), StatusCode::InvalidHandle);
            assert_eq!(
                acacia_render_graph_last_error_code(),
                render_graph_error_code(&RenderGraphError::InvalidHandle) as i32
            );
            acacia_raster_pass_abort();
        }
    });

    let rhi = unwrap_rhi_graph(graph);
    assert_eq!(rhi.pass_count(), 2);
}

#[test]
fn render_feature_register_places_host_feature_with_full_metadata() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(RenderFeatureConstructorRegistry::new());
    assemble_default_renderers(&mut world).expect("default renderers assemble");

    enter_world(&mut world, |scope| {
        let id = b"csharp::CustomOutline";
        let name = b"Custom Outline";
        let desc = b"Draws an outline";
        let event = b"AfterOpaques";
        let flags = FLAG_IS_ACTIVE | FLAG_IN_CAPTURE | FLAG_READS_MOTION;
        // SAFETY: valid UTF-8 byte slices and null renderer pointer for default renderer.
        let status = unsafe {
            acacia_render_feature_register(
                0,
                std::ptr::null(),
                id.as_ptr(),
                id.len() as i32,
                name.as_ptr(),
                name.len() as i32,
                desc.as_ptr(),
                desc.len() as i32,
                event.as_ptr(),
                event.len() as i32,
                25,
                flags,
                0b111,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // Unknown flags are rejected.
        // SAFETY: valid UTF-8 byte slices.
        let bad = unsafe {
            acacia_render_feature_register(
                0,
                std::ptr::null(),
                id.as_ptr(),
                id.len() as i32,
                name.as_ptr(),
                name.len() as i32,
                desc.as_ptr(),
                desc.len() as i32,
                event.as_ptr(),
                event.len() as i32,
                25,
                1 << 30,
                0b111,
            )
        };
        assert_eq!(bad, StatusCode::InvalidArgument);

        scope.with_mut(|world| {
            let info = acacia_render::config::renderer_feature_info(world, CameraSourceKind::Camera3D, None)
                .expect("3D renderer assembled");
            let entry = info
                .iter()
                .find(|item| item.id == "csharp::CustomOutline")
                .expect("registered feature appears in renderer");
            assert_eq!(entry.name, "Custom Outline");
            assert_eq!(entry.description, "Draws an outline");
            assert_eq!(entry.order, 25);
            assert!(entry.enabled);
        });
    })
    .expect("world entered");

    // Verify graph wrapper works on empty graph without panic.
    let rhi = RhiRenderGraph::new(16, 16);
    let _graph = wrap_rhi_graph(rhi, None);
}
