mod compute_pass;
mod context;
mod raster_pass;

pub use compute_pass::{
    acacia_compute_pass_abort, acacia_compute_pass_allow_pass_culling, acacia_compute_pass_begin,
    acacia_compute_pass_dispatch, acacia_compute_pass_end, acacia_compute_pass_read_buffer,
    acacia_compute_pass_read_texture, acacia_compute_pass_set_global_float, acacia_compute_pass_set_global_matrix,
    acacia_compute_pass_set_global_texture, acacia_compute_pass_set_global_vector, acacia_compute_pass_set_keyword,
    acacia_compute_pass_write_buffer, acacia_compute_pass_write_texture,
};
pub use context::{
    acacia_render_graph_context_get_camera, acacia_render_graph_context_get_info,
    acacia_render_graph_context_get_matrices,
};
pub use raster_pass::{
    acacia_raster_pass_abort, acacia_raster_pass_allow_pass_culling, acacia_raster_pass_begin, acacia_raster_pass_blit,
    acacia_raster_pass_blur, acacia_raster_pass_clear, acacia_raster_pass_draw_mesh,
    acacia_raster_pass_draw_renderer_list, acacia_raster_pass_end, acacia_raster_pass_read_buffer,
    acacia_raster_pass_read_depth, acacia_raster_pass_read_texture, acacia_raster_pass_set_global_float,
    acacia_raster_pass_set_global_matrix, acacia_raster_pass_set_global_texture, acacia_raster_pass_set_global_vector,
    acacia_raster_pass_set_keyword, acacia_raster_pass_write_buffer, acacia_raster_pass_write_color,
    acacia_raster_pass_write_color_cleared, acacia_raster_pass_write_depth, acacia_raster_pass_write_depth_cleared,
};

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use acacia_core::{AssetId, Color};
use acacia_ffi_abi::{Out, slice, utf8};
use acacia_render::engine::{
    HostRenderFeatureDesc, RenderGraphContextDesc, buffer_handle_to_raw, register_host_render_feature_with_desc,
    render_graph_context_desc, render_graph_error_code, rendering_paths_from_bits, texture_handle_from_raw,
    texture_handle_to_raw,
};
use acacia_render::script_feature::ScriptFeatureSubmissionError;
use acacia_render::{
    BlitDesc, BlurDesc, ClearDesc, ComputeDispatchDesc, DrawMeshDesc, GraphBufferDesc, GraphBufferUsage,
    GraphTextureDesc, GraphTextureSize, RenderBufferHandle, RenderGraph, RenderGraphContext, RenderGraphError,
    RenderTextureHandle, RendererListDesc,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};
use glam::{Mat4, Vec4};

use super::features::{config_error_status, parse_event, parse_kind, parse_renderer_id};

const FLAG_IS_ACTIVE: u32 = 1 << 0;
const FLAG_IN_CAPTURE: u32 = 1 << 1;
const FLAG_JITTER: u32 = 1 << 2;
const FLAG_READS_MOTION: u32 = 1 << 3;
const FLAG_DRAWN_ON_DEMAND: u32 = 1 << 4;
const FLAG_DRAWS_ONCE_PER_FRAME: u32 = 1 << 5;
const ALL_FEATURE_FLAGS: u32 = FLAG_IS_ACTIVE
    | FLAG_IN_CAPTURE
    | FLAG_JITTER
    | FLAG_READS_MOTION
    | FLAG_DRAWN_ON_DEMAND
    | FLAG_DRAWS_ONCE_PER_FRAME;

const CTX_FLAG_HISTORY_VALID: u32 = 1 << 0;
const CTX_FLAG_HAS_CAMERA: u32 = 1 << 1;
const CTX_FLAG_HAS_VIEW_PROJ: u32 = 1 << 2;
const CTX_FLAG_HAS_PREV_VIEW_PROJ: u32 = 1 << 3;

const CAM_FLAG_HAS_ENTITY: u8 = 1 << 0;
const CAM_FLAG_IS_MAIN: u8 = 1 << 1;
const CAM_FLAG_IS_CAPTURE: u8 = 1 << 2;
const CAM_FLAG_HAS_RENDERER: u8 = 1 << 3;

const STATE_PRESENT_BLOCK: u32 = 1 << 0;
const STATE_DEPTH_TEST: u32 = 1 << 1;
const STATE_DEPTH_WRITE: u32 = 1 << 2;
const STATE_DOUBLE_SIDED: u32 = 1 << 3;
const STATE_COLOR_WRITE: u32 = 1 << 4;
const STATE_DEPTH_BIAS: u32 = 1 << 5;
const STATE_DEPTH_BIAS_SLOPE: u32 = 1 << 6;
const STATE_STENCIL_REF: u32 = 1 << 7;

enum GraphBacking {
    Borrowed(NonNull<RenderGraph>),
    Owned(Box<RenderGraph>),
}

enum StagedRasterStep {
    ReadTexture(RenderTextureHandle),
    WriteColor(RenderTextureHandle),
    WriteColorCleared(RenderTextureHandle, Color),
    ReadDepth(RenderTextureHandle),
    WriteDepth(RenderTextureHandle),
    WriteDepthCleared(RenderTextureHandle, f32),
    ReadBuffer(RenderBufferHandle),
    WriteBuffer(RenderBufferHandle),
    SetGlobalFloat(String, f32),
    SetGlobalVector(String, Vec4),
    SetGlobalMatrix(String, Mat4),
    SetGlobalTexture(String, RenderTextureHandle),
    SetKeyword(String, bool),
    AllowPassCulling(bool),
    Clear(ClearDesc),
    Blit(BlitDesc),
    Blur(BlurDesc),
    DrawRendererList(RendererListDesc),
    DrawMesh(DrawMeshDesc),
}

enum StagedComputeStep {
    ReadTexture(RenderTextureHandle),
    WriteTexture(RenderTextureHandle),
    ReadBuffer(RenderBufferHandle),
    WriteBuffer(RenderBufferHandle),
    SetGlobalFloat(String, f32),
    SetGlobalVector(String, Vec4),
    SetGlobalMatrix(String, Mat4),
    SetGlobalTexture(String, RenderTextureHandle),
    SetKeyword(String, bool),
    AllowPassCulling(bool),
    Dispatch(ComputeDispatchDesc),
}

enum PendingPass {
    Raster {
        name: String,
        steps: Vec<StagedRasterStep>,
    },
    Compute {
        name: String,
        steps: Vec<StagedComputeStep>,
    },
}

struct ActiveGraphEntry {
    backing: GraphBacking,
    context: RenderGraphContextDesc,
    serial: u64,
    active_pass: Option<PendingPass>,
}

impl ActiveGraphEntry {
    fn graph(&self) -> &RenderGraph {
        match &self.backing {
            // SAFETY: Borrowed entries are pushed by `enter_render_graph` and popped
            // by `GraphScopeGuard` before the caller's `&mut RenderGraph` is reused.
            GraphBacking::Borrowed(ptr) => unsafe { ptr.as_ref() },
            GraphBacking::Owned(boxed) => boxed,
        }
    }

    fn graph_mut(&mut self) -> &mut RenderGraph {
        match &mut self.backing {
            // SAFETY: Borrowed entries are exclusively accessed on this thread through
            // `ACTIVE_GRAPHS.borrow_mut()` while the enclosing `enter_render_graph` is live.
            GraphBacking::Borrowed(ptr) => unsafe { ptr.as_mut() },
            GraphBacking::Owned(boxed) => boxed,
        }
    }
}

thread_local! {
    static ACTIVE_GRAPHS: RefCell<Vec<ActiveGraphEntry>> = const { RefCell::new(Vec::new()) };
    static NEXT_GRAPH_SERIAL: Cell<u64> = const { Cell::new(0) };
    static LAST_GRAPH_ERROR_CODE: Cell<i32> = const { Cell::new(-1) };
}

struct GraphScopeGuard {
    depth: usize,
    serial: u64,
}

impl Drop for GraphScopeGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_GRAPHS.try_with(|graphs| {
            let mut graphs = graphs.borrow_mut();
            debug_assert!(
                graphs.len() == self.depth + 1 && graphs[self.depth].serial == self.serial,
                "active render graph scope popped out of order"
            );
            graphs.truncate(self.depth);
        });
    }
}

fn next_serial() -> u64 {
    NEXT_GRAPH_SERIAL.with(|next| {
        let value = next.get();
        next.set(value.wrapping_add(1));
        value
    })
}

/// Bind `graph` and `ctx` as the active render graph on this thread for the
/// duration of `f` so C ABI render graph and pass builder exports can record
/// passes directly into it.
pub fn enter_render_graph<R>(graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>, f: impl FnOnce() -> R) -> R {
    let serial = next_serial();
    let desc = render_graph_context_desc(ctx);
    let ptr = NonNull::from(graph);
    let depth = ACTIVE_GRAPHS.with(|graphs| {
        let mut graphs = graphs.borrow_mut();
        graphs.push(ActiveGraphEntry {
            backing: GraphBacking::Borrowed(ptr),
            context: desc,
            serial,
            active_pass: None,
        });
        graphs.len() - 1
    });
    let _guard = GraphScopeGuard { depth, serial };
    f()
}

pub(super) fn push_owned_render_graph(graph: RenderGraph, context: RenderGraphContextDesc) {
    let serial = next_serial();
    ACTIVE_GRAPHS.with(|graphs| {
        graphs.borrow_mut().push(ActiveGraphEntry {
            backing: GraphBacking::Owned(Box::new(graph)),
            context,
            serial,
            active_pass: None,
        });
    });
}

pub(super) fn take_owned_render_graph() -> Result<RenderGraph, StatusCode> {
    ACTIVE_GRAPHS.with(|graphs| {
        let mut graphs = graphs.borrow_mut();
        let Some(top) = graphs.last() else {
            set_last_error("no active frame render graph on this thread");
            return Err(StatusCode::NotReady);
        };
        if !matches!(top.backing, GraphBacking::Owned(_)) {
            set_last_error("active render graph is not a frame-owned graph");
            return Err(StatusCode::NotReady);
        }
        if top.active_pass.is_some() {
            set_last_error("cannot execute render graph while a pass builder is still open");
            return Err(StatusCode::NotReady);
        }
        let Some(entry) = graphs.pop() else {
            return Err(StatusCode::NotReady);
        };
        match entry.backing {
            GraphBacking::Owned(boxed) => Ok(*boxed),
            GraphBacking::Borrowed(_) => Err(StatusCode::NotReady),
        }
    })
}

pub(super) fn abort_owned_render_graph() {
    let _ = ACTIVE_GRAPHS.try_with(|graphs| {
        let mut graphs = graphs.borrow_mut();
        if graphs
            .last()
            .is_some_and(|entry| matches!(entry.backing, GraphBacking::Owned(_)))
        {
            graphs.pop();
        }
    });
}

pub(super) fn clear_last_graph_error() {
    LAST_GRAPH_ERROR_CODE.with(|code| code.set(-1));
}

pub(super) fn record_graph_error(error: RenderGraphError) -> StatusCode {
    LAST_GRAPH_ERROR_CODE.with(|code| code.set(render_graph_error_code(&error) as i32));
    set_last_error(&error.to_string());
    match error {
        RenderGraphError::InvalidHandle => StatusCode::InvalidHandle,
        RenderGraphError::DuplicateResource(_) => StatusCode::AlreadyExists,
        RenderGraphError::ResourceNotFound(_) => StatusCode::ReferenceNotFound,
        RenderGraphError::UnsupportedOperation { .. } | RenderGraphError::DepthResolveUnavailable(_) => {
            StatusCode::Unsupported
        }
        RenderGraphError::GpuFailure { .. } => StatusCode::InternalError,
        _ => StatusCode::InvalidArgument,
    }
}

fn with_active_graph<R>(f: impl FnOnce(&ActiveGraphEntry) -> R) -> Option<R> {
    ACTIVE_GRAPHS.with(|graphs| {
        let graphs = graphs.borrow();
        let top = graphs.last()?;
        Some(f(top))
    })
}

fn with_active_graph_mut<R>(f: impl FnOnce(&mut ActiveGraphEntry) -> R) -> Option<R> {
    ACTIVE_GRAPHS.with(|graphs| {
        let mut graphs = graphs.borrow_mut();
        let top = graphs.last_mut()?;
        Some(f(top))
    })
}

fn no_active_graph() -> StatusCode {
    clear_last_graph_error();
    set_last_error("no active render graph on this thread");
    StatusCode::NotReady
}

fn parse_bool_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// # Safety
/// `ptr` is null or points to 16 readable bytes.
unsafe fn parse_optional_asset_id(ptr: *const u8, param_name: &'static str) -> Result<Option<AssetId>, StatusCode> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: caller guarantees `ptr` points to 16 readable bytes when non-null.
    let bytes = match unsafe { slice(ptr, 16) } {
        Ok(bytes) => bytes,
        Err(err) => return Err(report(param_name, err)),
    };
    let mut array = [0_u8; 16];
    array.copy_from_slice(bytes);
    let id = acacia_core::engine::asset_id_from_bytes(array);
    Ok((id != AssetId::NIL).then_some(id))
}

/// # Safety
/// `ptr` is null or points to 16 readable `f32` values.
unsafe fn parse_optional_mat4(ptr: *const f32, param_name: &str) -> Result<Option<Mat4>, StatusCode> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: caller guarantees `ptr` points to 16 readable floats when non-null.
    let floats = match unsafe { slice(ptr, 16) } {
        Ok(floats) => floats,
        Err(err) => {
            set_last_error(&format!("{param_name}: {err}"));
            return Err(err.into());
        }
    };
    let mat = Mat4::from_cols_slice(floats);
    if !mat.is_finite() {
        return Err(record_graph_error(RenderGraphError::InvalidParameterValue {
            name: param_name.to_owned(),
        }));
    }
    Ok(Some(mat))
}

fn validate_color_arg(r: f32, g: f32, b: f32, a: f32) -> Result<Color, StatusCode> {
    Color::try_new(r, g, b, a).ok_or_else(|| record_graph_error(RenderGraphError::InvalidColor))
}

fn validate_param_name(name: &str) -> Result<(), StatusCode> {
    if name.trim().is_empty() {
        return Err(record_graph_error(RenderGraphError::InvalidParameterName {
            name: name.to_owned(),
        }));
    }
    Ok(())
}

/// Register a host-driven script render feature with full metadata on the addressed renderer.
///
/// # Safety
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `feature_id_ptr`, `name_ptr`, `description_ptr`, and `event_ptr` reference readable UTF-8 spans
/// of their stated lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_feature_register(
    kind: u32,
    renderer_id_ptr: *const u8,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    name_ptr: *const u8,
    name_len: i32,
    description_ptr: *const u8,
    description_len: i32,
    event_ptr: *const u8,
    event_len: i32,
    order: i32,
    flags: u32,
    rendering_paths_bits: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        if flags & !ALL_FEATURE_FLAGS != 0 {
            set_last_error("unknown feature metadata flags");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 spans.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(value) => value,
            Err(err) => return report("feature_id_ptr", err),
        };
        // SAFETY: caller guarantees readable UTF-8 spans.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(value) => value,
            Err(err) => return report("name_ptr", err),
        };
        // SAFETY: caller guarantees readable UTF-8 spans.
        let description = match unsafe { utf8(description_ptr, description_len) } {
            Ok(value) => value,
            Err(err) => return report("description_ptr", err),
        };
        // SAFETY: caller guarantees readable UTF-8 spans.
        let event_str = match unsafe { utf8(event_ptr, event_len) } {
            Ok(value) => value,
            Err(err) => return report("event_ptr", err),
        };
        let event = match parse_event(event_str) {
            Ok(event) => event,
            Err(status) => return status,
        };
        let desc = HostRenderFeatureDesc {
            id: feature_id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            event,
            order,
            is_active: flags & FLAG_IS_ACTIVE != 0,
            in_capture: flags & FLAG_IN_CAPTURE != 0,
            rendering_paths: rendering_paths_from_bits(rendering_paths_bits),
            jitter: flags & FLAG_JITTER != 0,
            reads_motion: flags & FLAG_READS_MOTION != 0,
            drawn_on_demand: flags & FLAG_DRAWN_ON_DEMAND != 0,
            draws_once_per_frame: flags & FLAG_DRAWS_ONCE_PER_FRAME != 0,
        };
        with_world_mut(
            |world| match register_host_render_feature_with_desc(world, kind, renderer, desc) {
                Ok(()) => StatusCode::Ok,
                Err(ScriptFeatureSubmissionError::Config(err)) => config_error_status(err),
                Err(ScriptFeatureSubmissionError::Graph(err)) => record_graph_error(err),
                Err(err) => {
                    set_last_error(&err.to_string());
                    StatusCode::InvalidArgument
                }
            },
        )
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Return the [`RenderGraphError`] discriminant from the most recent failed render graph
/// FFI call on this thread, or `-1` if the last call succeeded or failed outside `RenderGraphError`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_last_error_code() -> i32 {
    acacia_ffi_abi::guard(|| LAST_GRAPH_ERROR_CODE.with(Cell::get))
}

fn read_optional_texture_handle(
    out_handle: Out<'_, u64>,
    lookup: impl FnOnce(&RenderGraph) -> Option<RenderTextureHandle>,
) -> StatusCode {
    clear_last_graph_error();
    if out_handle.is_null() {
        set_last_error("out_handle is null");
        return StatusCode::InvalidArgument;
    }
    with_active_graph(|entry| {
        let raw = lookup(entry.graph()).map_or(0, texture_handle_to_raw);
        out_handle.write(raw);
        StatusCode::Ok
    })
    .unwrap_or_else(no_active_graph)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_camera_color(out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_optional_texture_handle(out_handle, RenderGraph::camera_color))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_camera_depth(out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_optional_texture_handle(out_handle, RenderGraph::camera_depth))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_camera_ldr(out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_optional_texture_handle(out_handle, RenderGraph::camera_ldr))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_frame_output(out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_optional_texture_handle(out_handle, RenderGraph::frame_output))
}

/// Look up a named texture on the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_texture(
    name_ptr: *const u8,
    name_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_handle.is_null() {
            set_last_error("out_handle is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        with_active_graph(|entry| {
            let raw = entry.graph().texture(name).map_or(0, texture_handle_to_raw);
            out_handle.write(raw);
            StatusCode::Ok
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Declare a transient texture on the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_create_texture(
    name_ptr: *const u8,
    name_len: i32,
    format: u8,
    size_kind: u8,
    scale: f32,
    reference_handle: u64,
    width: u32,
    height: u32,
    mip_levels: u32,
    sample_count: u32,
    has_clear_color: u8,
    clear_r: f32,
    clear_g: f32,
    clear_b: f32,
    clear_a: f32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_handle.is_null() {
            set_last_error("out_handle is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let Some(format) = acacia_gpu::engine::texture_format_from_u8(format) else {
            set_last_error(&format!("invalid TextureFormat value {format}"));
            return StatusCode::InvalidArgument;
        };
        let size = match size_kind {
            0 => GraphTextureSize::ViewportRelative { scale },
            1 => GraphTextureSize::OutputRelative { scale },
            2 => GraphTextureSize::Matching {
                reference: texture_handle_from_raw(reference_handle),
                scale,
            },
            3 => GraphTextureSize::Fixed { width, height },
            _ => {
                set_last_error(&format!("invalid GraphTextureSize kind {size_kind}"));
                return StatusCode::InvalidArgument;
            }
        };
        let clear_color = match parse_bool_u8(has_clear_color, "has_clear_color") {
            Ok(false) => None,
            Ok(true) => match validate_color_arg(clear_r, clear_g, clear_b, clear_a) {
                Ok(color) => Some(color),
                Err(status) => return status,
            },
            Err(status) => return status,
        };
        let desc = GraphTextureDesc::new(name, format)
            .with_size(size)
            .with_mip_levels(mip_levels)
            .with_sample_count(sample_count)
            .with_clear_color(clear_color);
        with_active_graph_mut(|entry| match entry.graph_mut().create_texture(desc) {
            Ok(handle) => {
                out_handle.write(texture_handle_to_raw(handle));
                StatusCode::Ok
            }
            Err(error) => record_graph_error(error),
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Declare a transient buffer on the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_create_buffer(
    name_ptr: *const u8,
    name_len: i32,
    size: u64,
    usage_bits: u32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_handle.is_null() {
            set_last_error("out_handle is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let Some(usage) = GraphBufferUsage::from_bits(usage_bits) else {
            return record_graph_error(RenderGraphError::InvalidBufferUsage);
        };
        let desc = GraphBufferDesc::new(name, size).with_usage(usage);
        with_active_graph_mut(|entry| match entry.graph_mut().create_buffer(desc) {
            Ok(handle) => {
                out_handle.write(buffer_handle_to_raw(handle));
                StatusCode::Ok
            }
            Err(error) => record_graph_error(error),
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Import an external `RuntimeRenderTexture` handle into the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_import_texture(
    name_ptr: *const u8,
    name_len: i32,
    texture_handle: u64,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_handle.is_null() {
            set_last_error("out_handle is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        with_active_graph_mut(|entry| {
            match acacia_render::engine::render_graph_import_texture(entry.graph_mut(), name, texture_handle) {
                Ok(handle) => {
                    out_handle.write(texture_handle_to_raw(handle));
                    StatusCode::Ok
                }
                Err(error) => record_graph_error(error),
            }
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Import an external `ComputeBuffer` handle into the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_import_buffer(
    name_ptr: *const u8,
    name_len: i32,
    buffer_handle: u64,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_handle.is_null() {
            set_last_error("out_handle is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        with_active_graph_mut(|entry| {
            match acacia_render::engine::render_graph_import_buffer(entry.graph_mut(), name, buffer_handle) {
                Ok(handle) => {
                    out_handle.write(buffer_handle_to_raw(handle));
                    StatusCode::Ok
                }
                Err(error) => record_graph_error(error),
            }
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Look up and import a previous-frame history texture into the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_read_history(
    name_ptr: *const u8,
    name_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_handle.is_null() {
            set_last_error("out_handle is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        with_active_graph_mut(|entry| match entry.graph_mut().read_history(name) {
            Ok(handle) => {
                out_handle.write(handle.map_or(0, texture_handle_to_raw));
                StatusCode::Ok
            }
            Err(error) => record_graph_error(error),
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Retain a graph-owned texture for next-frame history reads.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_keep_history(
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
        let handle = texture_handle_from_raw(texture_handle);
        with_active_graph_mut(|entry| match entry.graph_mut().keep_history(name, handle) {
            Ok(()) => StatusCode::Ok,
            Err(error) => record_graph_error(error),
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Publish a texture as the latest scene color returned by `camera_color`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_publish_scene_color(texture_handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let handle = texture_handle_from_raw(texture_handle);
        with_active_graph_mut(|entry| match entry.graph_mut().publish_scene_color(handle) {
            Ok(()) => StatusCode::Ok,
            Err(error) => record_graph_error(error),
        })
        .unwrap_or_else(no_active_graph)
    })
}

fn with_raster_pass(f: impl FnOnce(&RenderGraph, &mut Vec<StagedRasterStep>) -> Result<(), StatusCode>) -> StatusCode {
    with_active_graph_mut(|entry| {
        if !matches!(entry.active_pass, Some(PendingPass::Raster { .. })) {
            set_last_error("no active raster pass builder on this thread");
            return StatusCode::NotReady;
        }
        let mut pass = entry.active_pass.take();
        let result = match pass.as_mut() {
            Some(PendingPass::Raster { steps, .. }) => f(entry.graph(), steps),
            _ => Err(StatusCode::NotReady),
        };
        entry.active_pass = pass;
        match result {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
    .unwrap_or_else(no_active_graph)
}

fn with_compute_pass(
    f: impl FnOnce(&RenderGraph, &mut Vec<StagedComputeStep>) -> Result<(), StatusCode>,
) -> StatusCode {
    with_active_graph_mut(|entry| {
        if !matches!(entry.active_pass, Some(PendingPass::Compute { .. })) {
            set_last_error("no active compute pass builder on this thread");
            return StatusCode::NotReady;
        }
        let mut pass = entry.active_pass.take();
        let result = match pass.as_mut() {
            Some(PendingPass::Compute { steps, .. }) => f(entry.graph(), steps),
            _ => Err(StatusCode::NotReady),
        };
        entry.active_pass = pass;
        match result {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
    .unwrap_or_else(no_active_graph)
}

#[cfg(test)]
#[path = "../tests/render_pipeline/render_graph.rs"]
mod tests;
