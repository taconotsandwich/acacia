use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, utf8};
use acacia_render::engine::{
    buffer_handle_from_raw, culling_results_from_raw, primitive_topology_from_u8, render_sort_criteria_from_u8,
    texture_handle_from_raw, validate_buffer_handle, validate_color_texture_handle, validate_depth_texture_handle,
    validate_texture_handle,
};
use acacia_render::material::MaterialPassTag;
use acacia_render::{
    BlitDesc, BlurDesc, ClearDesc, DrawMeshDesc, RenderGraphError, RenderStateBlock, RendererListDesc,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use glam::{Mat4, Vec4};

use super::{
    PendingPass, STATE_COLOR_WRITE, STATE_DEPTH_BIAS, STATE_DEPTH_BIAS_SLOPE, STATE_DEPTH_TEST, STATE_DEPTH_WRITE,
    STATE_DOUBLE_SIDED, STATE_PRESENT_BLOCK, STATE_STENCIL_REF, StagedRasterStep, clear_last_graph_error,
    no_active_graph, parse_bool_u8, parse_optional_asset_id, parse_optional_mat4, record_graph_error,
    validate_color_arg, validate_param_name, with_active_graph_mut, with_raster_pass,
};

/// Begin a scoped raster pass on the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_begin(name_ptr: *const u8, name_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if name.trim().is_empty() {
            return record_graph_error(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        with_active_graph_mut(|entry| {
            if entry.active_pass.is_some() {
                set_last_error("a render pass builder is already active on this render graph");
                return StatusCode::NotReady;
            }
            entry.active_pass = Some(PendingPass::Raster {
                name: name.to_owned(),
                steps: Vec::new(),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Commit the active raster pass into the scoped render graph.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_end() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        with_active_graph_mut(|entry| {
            let Some(PendingPass::Raster { name, steps }) = entry.active_pass.take() else {
                set_last_error("no active raster pass builder to commit");
                return StatusCode::NotReady;
            };
            match entry.graph_mut().add_raster_pass(&name, |pass| {
                for step in steps {
                    match step {
                        StagedRasterStep::ReadTexture(h) => pass.read_texture(h)?,
                        StagedRasterStep::WriteColor(h) => pass.write_color(h)?,
                        StagedRasterStep::WriteColorCleared(h, c) => pass.write_color_cleared(h, c)?,
                        StagedRasterStep::ReadDepth(h) => pass.read_depth(h)?,
                        StagedRasterStep::WriteDepth(h) => pass.write_depth(h)?,
                        StagedRasterStep::WriteDepthCleared(h, d) => pass.write_depth_cleared(h, d)?,
                        StagedRasterStep::ReadBuffer(h) => pass.read_buffer(h)?,
                        StagedRasterStep::WriteBuffer(h) => pass.write_buffer(h)?,
                        StagedRasterStep::SetGlobalFloat(n, v) => pass.set_global_float(&n, v)?,
                        StagedRasterStep::SetGlobalVector(n, v) => pass.set_global_vector(&n, v)?,
                        StagedRasterStep::SetGlobalMatrix(n, m) => pass.set_global_matrix(&n, m)?,
                        StagedRasterStep::SetGlobalTexture(n, h) => pass.set_global_texture(&n, h)?,
                        StagedRasterStep::SetKeyword(n, e) => pass.set_keyword(&n, e)?,
                        StagedRasterStep::AllowPassCulling(a) => pass.allow_pass_culling(a),
                        StagedRasterStep::Clear(desc) => pass.clear(desc)?,
                        StagedRasterStep::Blit(desc) => pass.blit(desc)?,
                        StagedRasterStep::Blur(desc) => pass.blur(desc)?,
                        StagedRasterStep::DrawRendererList(desc) => pass.draw_renderer_list(desc)?,
                        StagedRasterStep::DrawMesh(desc) => pass.draw_mesh(desc)?,
                    }
                }
                Ok(())
            }) {
                Ok(()) => StatusCode::Ok,
                Err(error) => record_graph_error(error),
            }
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Abort and discard the active raster pass builder without modifying the graph.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_abort() {
    acacia_ffi_abi::guard(|| {
        let _ = with_active_graph_mut(|entry| {
            if matches!(entry.active_pass, Some(PendingPass::Raster { .. })) {
                entry.active_pass = None;
            }
        });
    });
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_read_texture(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = texture_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::ReadTexture(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_write_color(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = texture_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_color_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::WriteColor(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_write_color_cleared(handle: u64, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let color = match validate_color_arg(r, g, b, a) {
            Ok(color) => color,
            Err(status) => return status,
        };
        let h = texture_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_color_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::WriteColorCleared(h, color));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_read_depth(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = texture_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_depth_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::ReadDepth(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_write_depth(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = texture_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_depth_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::WriteDepth(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_write_depth_cleared(handle: u64, depth: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if !depth.is_finite() || !(0.0..=1.0).contains(&depth) {
            return record_graph_error(RenderGraphError::InvalidDepth { depth });
        }
        let h = texture_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_depth_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::WriteDepthCleared(h, depth));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_read_buffer(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = buffer_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_buffer_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::ReadBuffer(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_write_buffer(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = buffer_handle_from_raw(handle);
        with_raster_pass(|graph, steps| {
            validate_buffer_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::WriteBuffer(h));
            Ok(())
        })
    })
}

/// Bind a float global on the active raster pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_set_global_float(
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        if !value.is_finite() {
            return record_graph_error(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::SetGlobalFloat(name.to_owned(), value));
            Ok(())
        })
    })
}

/// Bind a vector global on the active raster pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_set_global_vector(
    name_ptr: *const u8,
    name_len: i32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        let value = Vec4::new(x, y, z, w);
        if !value.is_finite() {
            return record_graph_error(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::SetGlobalVector(name.to_owned(), value));
            Ok(())
        })
    })
}

/// Bind a matrix global on the active raster pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes; `matrix_ptr` points to 16 readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_set_global_matrix(
    name_ptr: *const u8,
    name_len: i32,
    matrix_ptr: *const f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        if matrix_ptr.is_null() {
            set_last_error("matrix_ptr is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees `matrix_ptr` points to 16 readable floats.
        let mat = match unsafe { parse_optional_mat4(matrix_ptr, name) } {
            Ok(Some(mat)) => mat,
            Ok(None) => return StatusCode::InvalidArgument,
            Err(status) => return status,
        };
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::SetGlobalMatrix(name.to_owned(), mat));
            Ok(())
        })
    })
}

/// Bind a sampled texture global on the active raster pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_set_global_texture(
    name_ptr: *const u8,
    name_len: i32,
    texture_handle: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        let h = texture_handle_from_raw(texture_handle);
        with_raster_pass(|graph, steps| {
            validate_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedRasterStep::SetGlobalTexture(name.to_owned(), h));
            Ok(())
        })
    })
}

/// Set a shader keyword on the active raster pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_set_keyword(name_ptr: *const u8, name_len: i32, enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        let enabled = match parse_bool_u8(enabled, "enabled") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::SetKeyword(name.to_owned(), enabled));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_allow_pass_culling(allow: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let allow = match parse_bool_u8(allow, "allow") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::AllowPassCulling(allow));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_clear(
    has_color: u8,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    has_depth: u8,
    depth: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let mut desc = ClearDesc::new();
        match parse_bool_u8(has_color, "has_color") {
            Ok(true) => match validate_color_arg(r, g, b, a) {
                Ok(color) => desc = desc.with_color(color),
                Err(status) => return status,
            },
            Ok(false) => {}
            Err(status) => return status,
        }
        match parse_bool_u8(has_depth, "has_depth") {
            Ok(true) => {
                if !depth.is_finite() || !(0.0..=1.0).contains(&depth) {
                    return record_graph_error(RenderGraphError::InvalidDepth { depth });
                }
                desc = desc.with_depth(depth);
            }
            Ok(false) => {}
            Err(status) => return status,
        }
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::Clear(desc));
            Ok(())
        })
    })
}

/// Record a fullscreen blit on the active raster pass.
///
/// # Safety
/// `material_id_ptr` is null or points to 16 readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_blit(
    source: u64,
    destination: u64,
    tint_r: f32,
    tint_g: f32,
    tint_b: f32,
    tint_a: f32,
    material_id_ptr: *const u8,
    pass_index: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let tint = match validate_color_arg(tint_r, tint_g, tint_b, tint_a) {
            Ok(tint) => tint,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `material_id_ptr` is null or 16 readable bytes.
        let material = match unsafe { parse_optional_asset_id(material_id_ptr, "material_id_ptr") } {
            Ok(id) => id,
            Err(status) => return status,
        };
        let src = texture_handle_from_raw(source);
        let dst = texture_handle_from_raw(destination);
        let mut desc = BlitDesc::new(src, dst).with_tint(tint).with_pass_index(pass_index);
        if let Some(material_id) = material {
            desc = desc.with_material(material_id);
        }
        with_raster_pass(|graph, steps| {
            validate_color_texture_handle(graph, src).map_err(record_graph_error)?;
            validate_color_texture_handle(graph, dst).map_err(record_graph_error)?;
            if src == dst {
                return Err(record_graph_error(RenderGraphError::SameSourceAndDestination {
                    target: "blit_target".to_owned(),
                }));
            }
            steps.push(StagedRasterStep::Blit(desc));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_raster_pass_blur(source: u64, destination: u64, sigma: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if !sigma.is_finite() || sigma <= 0.0 {
            return record_graph_error(RenderGraphError::InvalidSigma { sigma });
        }
        let src = texture_handle_from_raw(source);
        let dst = texture_handle_from_raw(destination);
        with_raster_pass(|graph, steps| {
            validate_color_texture_handle(graph, src).map_err(record_graph_error)?;
            validate_color_texture_handle(graph, dst).map_err(record_graph_error)?;
            if src == dst {
                return Err(record_graph_error(RenderGraphError::SameSourceAndDestination {
                    target: "blur_target".to_owned(),
                }));
            }
            steps.push(StagedRasterStep::Blur(BlurDesc::new(src, dst, sigma)));
            Ok(())
        })
    })
}

/// Record a scene renderer list draw command on the active raster pass.
///
/// # Safety
/// `pass_tag_ptr` points to `pass_tag_len` readable UTF-8 bytes.
/// `override_material_id_ptr` is null or 16 readable bytes.
/// `view_matrix_ptr` and `projection_matrix_ptr` are null or 16 readable floats each.
/// When `has_culling_results == 1` and `culling_entities_len > 0`, `culling_entities_ptr`
/// points to `culling_entities_len` readable `u64` packed entity handles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_draw_renderer_list(
    pass_tag_ptr: *const u8,
    pass_tag_len: i32,
    sort_criteria: u8,
    has_culling_mask: u8,
    culling_mask: u32,
    override_material_id_ptr: *const u8,
    override_material_pass_index: u32,
    state_present_mask: u32,
    state_bool_mask: u32,
    depth_bias: i32,
    depth_bias_slope_scale: f32,
    stencil_reference: u32,
    view_matrix_ptr: *const f32,
    projection_matrix_ptr: *const f32,
    has_culling_results: u8,
    culling_entities_ptr: *const u64,
    culling_entities_len: i32,
    culling_results_mask: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let tag_str = match unsafe { utf8(pass_tag_ptr, pass_tag_len) } {
            Ok(name) => name,
            Err(err) => return report("pass_tag_ptr", err),
        };
        let Some(sort) = render_sort_criteria_from_u8(sort_criteria) else {
            set_last_error(&format!("invalid RenderSortCriteria value {sort_criteria}"));
            return StatusCode::InvalidArgument;
        };
        let mut desc = RendererListDesc::new(MaterialPassTag::new(tag_str))
            .with_sort_criteria(sort)
            .with_override_material_pass_index(override_material_pass_index);
        match parse_bool_u8(has_culling_mask, "has_culling_mask") {
            Ok(true) => desc = desc.with_culling_mask(culling_mask.into()),
            Ok(false) => {}
            Err(status) => return status,
        }
        // SAFETY: caller guarantees null or 16 readable bytes.
        match unsafe { parse_optional_asset_id(override_material_id_ptr, "override_material_id_ptr") } {
            Ok(Some(material_id)) => desc = desc.with_override_material(material_id),
            Ok(None) => {}
            Err(status) => return status,
        }
        if state_present_mask & STATE_PRESENT_BLOCK != 0 {
            let mut block = RenderStateBlock::new();
            if state_present_mask & STATE_DEPTH_TEST != 0 {
                block = block.with_depth_test(state_bool_mask & STATE_DEPTH_TEST != 0);
            }
            if state_present_mask & STATE_DEPTH_WRITE != 0 {
                block = block.with_depth_write(state_bool_mask & STATE_DEPTH_WRITE != 0);
            }
            if state_present_mask & STATE_DOUBLE_SIDED != 0 {
                block = block.with_double_sided(state_bool_mask & STATE_DOUBLE_SIDED != 0);
            }
            if state_present_mask & STATE_COLOR_WRITE != 0 {
                block = block.with_color_write(state_bool_mask & STATE_COLOR_WRITE != 0);
            }
            if state_present_mask & STATE_DEPTH_BIAS != 0 {
                block = block.with_depth_bias(depth_bias);
            }
            if state_present_mask & STATE_DEPTH_BIAS_SLOPE != 0 {
                if !depth_bias_slope_scale.is_finite() {
                    return record_graph_error(RenderGraphError::InvalidParameterValue {
                        name: "depth_bias_slope_scale".to_owned(),
                    });
                }
                block = block.with_depth_bias_slope_scale(depth_bias_slope_scale);
            }
            if state_present_mask & STATE_STENCIL_REF != 0 {
                block = block.with_stencil_reference(stencil_reference);
            }
            desc = desc.with_override_state(block);
        }
        // SAFETY: caller guarantees null or 16 readable floats.
        let view_mat = match unsafe { parse_optional_mat4(view_matrix_ptr, "view_matrix") } {
            Ok(mat) => mat,
            Err(status) => return status,
        };
        if let Some(mat) = view_mat {
            desc = desc.with_view_matrix(mat);
        }
        // SAFETY: caller guarantees null or 16 readable floats.
        let proj_mat = match unsafe { parse_optional_mat4(projection_matrix_ptr, "projection_matrix") } {
            Ok(mat) => mat,
            Err(status) => return status,
        };
        if let Some(mat) = proj_mat {
            desc = desc.with_projection_matrix(mat);
        }
        match parse_bool_u8(has_culling_results, "has_culling_results") {
            Ok(true) => {
                if culling_entities_len < 0 {
                    return report(
                        "culling_entities_ptr",
                        ArgError::NegativeLength {
                            len: i64::from(culling_entities_len),
                        },
                    );
                }
                if culling_entities_len > 0 && culling_entities_ptr.is_null() {
                    return report(
                        "culling_entities_ptr",
                        ArgError::Null {
                            len: Some(culling_entities_len as usize),
                        },
                    );
                }
                let entities = if culling_entities_len == 0 {
                    Vec::new()
                } else {
                    // SAFETY: `culling_entities_len > 0` checked non-null and caller guarantees readable `u64`s.
                    let raw =
                        unsafe { std::slice::from_raw_parts(culling_entities_ptr, culling_entities_len as usize) };
                    raw.iter()
                        .map(|&bits| Entity::new(bits as u32, (bits >> 32) as u32))
                        .collect()
                };
                let results = culling_results_from_raw(
                    entities,
                    culling_results_mask.into(),
                    view_mat.unwrap_or(Mat4::IDENTITY),
                    proj_mat.unwrap_or(Mat4::IDENTITY),
                );
                desc = desc.with_culling_results(results);
            }
            Ok(false) => {}
            Err(status) => return status,
        }
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::DrawRendererList(desc));
            Ok(())
        })
    })
}

/// Record a single-mesh draw command on the active raster pass.
///
/// # Safety
/// `mesh_id_ptr` and `material_id_ptr` each point to 16 readable bytes;
/// `transform_ptr` points to 16 readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_raster_pass_draw_mesh(
    mesh_id_ptr: *const u8,
    material_id_ptr: *const u8,
    transform_ptr: *const f32,
    submesh_index: u32,
    pass_index: u32,
    instance_count: u32,
    topology: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees 16 readable bytes or null.
        let mesh = match unsafe { parse_optional_asset_id(mesh_id_ptr, "mesh_id_ptr") } {
            Ok(Some(id)) => id,
            Ok(None) => return record_graph_error(RenderGraphError::InvalidHandle),
            Err(status) => return status,
        };
        // SAFETY: caller guarantees 16 readable bytes or null.
        let material = match unsafe { parse_optional_asset_id(material_id_ptr, "material_id_ptr") } {
            Ok(Some(id)) => id,
            Ok(None) => return record_graph_error(RenderGraphError::InvalidHandle),
            Err(status) => return status,
        };
        if transform_ptr.is_null() {
            set_last_error("transform_ptr is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees 16 readable floats.
        let transform = match unsafe { parse_optional_mat4(transform_ptr, "transform") } {
            Ok(Some(mat)) => mat,
            Ok(None) => return StatusCode::InvalidArgument,
            Err(status) => return status,
        };
        if instance_count == 0 {
            return record_graph_error(RenderGraphError::InvalidInstanceCount { count: 0 });
        }
        let Some(topology) = primitive_topology_from_u8(topology) else {
            set_last_error(&format!("invalid PrimitiveTopology value {topology}"));
            return StatusCode::InvalidArgument;
        };
        let desc = DrawMeshDesc::new(mesh, material, transform)
            .with_submesh_index(submesh_index)
            .with_pass_index(pass_index)
            .with_instance_count(instance_count)
            .with_topology(topology);
        with_raster_pass(|_, steps| {
            steps.push(StagedRasterStep::DrawMesh(desc));
            Ok(())
        })
    })
}
