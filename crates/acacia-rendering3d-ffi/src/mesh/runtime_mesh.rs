use acacia_core::{Color, Vector2, Vector3, Vector4};
use acacia_ffi_abi::{ArgError, Out, out_slice, slice};
use acacia_render3d::engine::{destroy_runtime_mesh, queue_finalized_runtime_mesh, runtime_mesh_handle_from_bits};
use acacia_render3d::{MeshData, RuntimeMeshError, RuntimeMeshRegistry};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world};
use acacia_scripting_core::{StatusCode, report};

use crate::ffi_types::FfiRuntimeMeshInfo;

/// Caller channel buffers as read by `acacia_ffi_abi::slice`. A zero count
/// reads as an empty slice, which for an optional channel means absent.
struct ChannelBuffers<'a> {
    positions: Result<&'a [[f32; 3]], ArgError>,
    normals: Result<&'a [[f32; 3]], ArgError>,
    uvs: Result<&'a [[f32; 2]], ArgError>,
    colors: Result<&'a [[f32; 4]], ArgError>,
    tangents: Result<&'a [[f32; 4]], ArgError>,
    indices: Result<&'a [u32], ArgError>,
}

/// Owned copies of the caller's channels converted into `MeshData` element types.
struct OwnedChannels {
    positions: Vec<Vector3>,
    normals: Vec<Vector3>,
    uvs: Vec<Vector2>,
    colors: Vec<Color>,
    tangents: Vec<Vector4>,
    indices: Vec<u32>,
}

impl OwnedChannels {
    fn as_mesh_data(&self) -> MeshData<'_> {
        MeshData {
            positions: &self.positions,
            indices: &self.indices,
            normals: &self.normals,
            uvs: &self.uvs,
            colors: &self.colors,
            tangents: &self.tangents,
        }
    }
}

/// A required channel: a bad buffer reports under `arg`, an empty one sets `empty`.
fn non_empty<'a, T>(buffer: Result<&'a [T], ArgError>, arg: &'static str, empty: &str) -> Result<&'a [T], StatusCode> {
    match buffer {
        Ok([]) => {
            set_last_error(empty);
            Err(StatusCode::InvalidArgument)
        }
        Ok(values) => Ok(values),
        Err(err) => Err(report(arg, err)),
    }
}

fn check_optional_len(channel: &'static str, expected: usize, found: usize) -> Result<(), StatusCode> {
    if found != 0 && found != expected {
        set_last_error(
            &RuntimeMeshError::ChannelLengthMismatch {
                channel,
                expected,
                found,
            }
            .to_string(),
        );
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

/// Validate buffer pointers in a fixed order (positions, indices, optional
/// channels) and convert them to owned math vectors for `RuntimeMeshRegistry`.
fn read_channels(buffers: ChannelBuffers<'_>) -> Result<OwnedChannels, StatusCode> {
    let positions = non_empty(buffers.positions, "positions_ptr", "mesh positions must be non-empty")?;
    let indices = non_empty(buffers.indices, "indices_ptr", "mesh indices must be non-empty")?;
    let normals = buffers.normals.map_err(|err| report("normals_ptr", err))?;
    let uvs = buffers.uvs.map_err(|err| report("uvs_ptr", err))?;
    let colors = buffers.colors.map_err(|err| report("colors_ptr", err))?;
    let tangents = buffers.tangents.map_err(|err| report("tangents_ptr", err))?;

    let vertex_count = positions.len();
    check_optional_len("normals", vertex_count, normals.len())?;
    check_optional_len("uvs", vertex_count, uvs.len())?;
    check_optional_len("colors", vertex_count, colors.len())?;
    check_optional_len("tangents", vertex_count, tangents.len())?;

    Ok(OwnedChannels {
        positions: positions.iter().copied().map(Vector3::from_array).collect(),
        normals: normals.iter().copied().map(Vector3::from_array).collect(),
        uvs: uvs.iter().copied().map(Vector2::from_array).collect(),
        colors: colors
            .iter()
            .map(|&[r, g, b, a]| acacia_core::Color::try_new(r, g, b, a))
            .collect::<Option<_>>()
            .ok_or_else(|| {
                set_last_error("mesh colors must have channels in 0..=1");
                StatusCode::InvalidArgument
            })?,
        tangents: tangents.iter().copied().map(Vector4::from_array).collect(),
        indices: indices.to_vec(),
    })
}

/// Create a [`acacia_render3d::RuntimeMesh`] in the world's
/// [`RuntimeMeshRegistry`] from caller-supplied vertex channels and a
/// triangle-list index buffer, writing its generational handle to `out_handle`.
///
/// # Safety
///
/// Each channel pointer points to its count of readable elements, or its count
/// is 0: `vertex_count` `[f32; 3]` at `positions_ptr`, `normal_count` `[f32; 3]`
/// at `normals_ptr`, `uv_count` `[f32; 2]` at `uvs_ptr`, `color_count`
/// `[f32; 4]` at `colors_ptr`, `tangent_count` `[f32; 4]` at `tangents_ptr`,
/// and `index_count` `u32` at `indices_ptr`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_mesh_create(
    positions_ptr: *const f32,
    vertex_count: u32,
    normals_ptr: *const f32,
    normal_count: u32,
    uvs_ptr: *const f32,
    uv_count: u32,
    colors_ptr: *const f32,
    color_count: u32,
    tangents_ptr: *const f32,
    tangent_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let buffers = ChannelBuffers {
            // SAFETY: caller passes `positions_ptr` as `vertex_count` readable `[f32; 3]` positions.
            positions: unsafe { slice(positions_ptr.cast::<[f32; 3]>(), vertex_count) },
            // SAFETY: caller passes `normals_ptr` as `normal_count` readable `[f32; 3]` normals.
            normals: unsafe { slice(normals_ptr.cast::<[f32; 3]>(), normal_count) },
            // SAFETY: caller passes `uvs_ptr` as `uv_count` readable `[f32; 2]` uvs.
            uvs: unsafe { slice(uvs_ptr.cast::<[f32; 2]>(), uv_count) },
            // SAFETY: caller passes `colors_ptr` as `color_count` readable `[f32; 4]` colors.
            colors: unsafe { slice(colors_ptr.cast::<[f32; 4]>(), color_count) },
            // SAFETY: caller passes `tangents_ptr` as `tangent_count` readable `[f32; 4]` tangents.
            tangents: unsafe { slice(tangents_ptr.cast::<[f32; 4]>(), tangent_count) },
            // SAFETY: caller passes `indices_ptr` as `index_count` readable `u32` indices.
            indices: unsafe { slice(indices_ptr, index_count) },
        };
        let channels = match read_channels(buffers) {
            Ok(channels) => channels,
            Err(status) => return status,
        };
        let mesh_data = channels.as_mesh_data();

        match write_world(|world| {
            let Some(mut registry) = world.get_resource_mut::<RuntimeMeshRegistry>() else {
                set_last_error("RuntimeMeshRegistry resource not found");
                return StatusCode::InternalError;
            };
            match registry.create(&mesh_data) {
                Ok(handle) => {
                    out_handle.write(handle.value());
                    StatusCode::Ok
                }
                Err(err) => {
                    set_last_error(&err.to_string());
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Replace the geometry of an existing runtime mesh in place, advancing its
/// revision so `MeshGpuStore` re-uploads it on the next frame.
///
/// # Safety
///
/// Identical buffer contract to [`acacia_runtime_mesh_create`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_mesh_update(
    handle: u64,
    positions_ptr: *const f32,
    vertex_count: u32,
    normals_ptr: *const f32,
    normal_count: u32,
    uvs_ptr: *const f32,
    uv_count: u32,
    colors_ptr: *const f32,
    color_count: u32,
    tangents_ptr: *const f32,
    tangent_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let buffers = ChannelBuffers {
            // SAFETY: caller passes `positions_ptr` as `vertex_count` readable `[f32; 3]` positions.
            positions: unsafe { slice(positions_ptr.cast::<[f32; 3]>(), vertex_count) },
            // SAFETY: caller passes `normals_ptr` as `normal_count` readable `[f32; 3]` normals.
            normals: unsafe { slice(normals_ptr.cast::<[f32; 3]>(), normal_count) },
            // SAFETY: caller passes `uvs_ptr` as `uv_count` readable `[f32; 2]` uvs.
            uvs: unsafe { slice(uvs_ptr.cast::<[f32; 2]>(), uv_count) },
            // SAFETY: caller passes `colors_ptr` as `color_count` readable `[f32; 4]` colors.
            colors: unsafe { slice(colors_ptr.cast::<[f32; 4]>(), color_count) },
            // SAFETY: caller passes `tangents_ptr` as `tangent_count` readable `[f32; 4]` tangents.
            tangents: unsafe { slice(tangents_ptr.cast::<[f32; 4]>(), tangent_count) },
            // SAFETY: caller passes `indices_ptr` as `index_count` readable `u32` indices.
            indices: unsafe { slice(indices_ptr, index_count) },
        };
        let channels = match read_channels(buffers) {
            Ok(channels) => channels,
            Err(status) => return status,
        };
        let Some(handle) = runtime_mesh_handle_from_bits(handle) else {
            set_last_error(&RuntimeMeshError::InvalidHandle.to_string());
            return StatusCode::InvalidArgument;
        };
        let mesh_data = channels.as_mesh_data();

        match write_world(|world| {
            let Some(mut registry) = world.get_resource_mut::<RuntimeMeshRegistry>() else {
                set_last_error("RuntimeMeshRegistry resource not found");
                return StatusCode::InternalError;
            };
            match registry.update(handle, &mesh_data) {
                Ok(()) => StatusCode::Ok,
                Err(err) => {
                    set_last_error(&err.to_string());
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the vertex count, index count, and local-space AABB of a live runtime mesh.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_mesh_get_info(handle: u64, out_info: Out<'_, FfiRuntimeMeshInfo>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_info.is_null() {
            return report("out_info", ArgError::Null { len: None });
        }
        let Some(handle) = runtime_mesh_handle_from_bits(handle) else {
            set_last_error(&RuntimeMeshError::InvalidHandle.to_string());
            return StatusCode::InvalidArgument;
        };

        match read_resource_optional::<RuntimeMeshRegistry, _>(|registry| {
            let Some(entry) = registry.get(handle) else {
                set_last_error(&RuntimeMeshError::InvalidHandle.to_string());
                return StatusCode::InvalidArgument;
            };
            let bounds = entry.bounds();
            out_info.write(FfiRuntimeMeshInfo {
                vertex_count: entry.vertex_count(),
                index_count: entry.index_count(),
                bounds_min_x: bounds.min().x,
                bounds_min_y: bounds.min().y,
                bounds_min_z: bounds.min().z,
                bounds_max_x: bounds.max().x,
                bounds_max_y: bounds.max().y,
                bounds_max_z: bounds.max().z,
            });
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("RuntimeMeshRegistry resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Destroy a runtime mesh, freeing its CPU geometry and any cached GPU buffers.
/// When called on a thread with no bound world (such as the CLR finalizer
/// thread), queues the handle on its owning registry's `DroppedHandles` for
/// destruction on the next `RuntimeMeshRelease`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_mesh_destroy(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(handle) = runtime_mesh_handle_from_bits(handle) else {
            set_last_error(&RuntimeMeshError::InvalidHandle.to_string());
            return StatusCode::InvalidArgument;
        };

        match write_world(|world| match destroy_runtime_mesh(world, handle) {
            Some(true) => StatusCode::Ok,
            Some(false) => {
                set_last_error(&RuntimeMeshError::InvalidHandle.to_string());
                StatusCode::InvalidArgument
            }
            None => {
                set_last_error("RuntimeMeshRegistry resource not found");
                StatusCode::InternalError
            }
        }) {
            Some(status) => status,
            None => {
                if queue_finalized_runtime_mesh(handle) {
                    StatusCode::Ok
                } else {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            }
        }
    })
}

/// Compute area-weighted smooth vertex normals from `positions_ptr` and CCW
/// triangle-list `indices_ptr`, writing `vertex_count` `[f32; 3]` normals into
/// `out_normals_ptr`. Pure math helper; needs no bound world.
///
/// # Safety
///
/// `positions_ptr` points to `vertex_count` readable `[f32; 3]` values,
/// `indices_ptr` points to `index_count` readable `u32` values, and
/// `out_normals_ptr` points to `out_normal_count` writable `[f32; 3]` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_mesh_generate_normals(
    positions_ptr: *const f32,
    vertex_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
    out_normals_ptr: *mut f32,
    out_normal_count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller passes `positions_ptr` as `vertex_count` readable `[f32; 3]` positions.
        let positions = match non_empty(
            unsafe { slice(positions_ptr.cast::<[f32; 3]>(), vertex_count) },
            "positions_ptr",
            "mesh positions must be non-empty",
        ) {
            Ok(positions) => positions,
            Err(status) => return status,
        };
        // SAFETY: caller passes `indices_ptr` as `index_count` readable `u32` indices.
        let indices = match non_empty(
            unsafe { slice(indices_ptr, index_count) },
            "indices_ptr",
            "mesh indices must be non-empty",
        ) {
            Ok(indices) => indices,
            Err(status) => return status,
        };
        // SAFETY: caller passes `out_normals_ptr` as `out_normal_count` writable `[f32; 3]` slots.
        let out_normals = match unsafe { out_slice(out_normals_ptr.cast::<[f32; 3]>(), out_normal_count) } {
            Ok(out_normals) => out_normals,
            Err(err) => return report("out_normals_ptr", err),
        };
        if out_normals.len() != positions.len() {
            set_last_error(&format!(
                "out_normal_count ({}) must match vertex_count ({})",
                out_normals.len(),
                positions.len()
            ));
            return StatusCode::InvalidArgument;
        }

        let position_vecs: Vec<Vector3> = positions.iter().copied().map(Vector3::from_array).collect();
        let normals = match MeshData::generate_normals(&position_vecs, indices) {
            Ok(normals) => normals,
            Err(err) => {
                set_last_error(&err.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        for (slot, normal) in out_normals.iter_mut().zip(normals.iter()) {
            slot.write(normal.to_array());
        }
        StatusCode::Ok
    })
}
