use acacia_ffi_abi::{ArgError, IdIn, required, slice};
use acacia_loader::AssetServer;
use acacia_mesh::{Mesh, MeshVertexAttributes, bounds_from_positions, encode_mesh, generate_tangents};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::{asset_id, read_resource_optional};

/// The vertex channels supplied by a `Mesh.Create`/`Update` call, copied from
/// the caller's buffers into owned `Vec`s. Each optional channel is either empty
/// or exactly `positions.len()` long.
pub(super) struct MeshChannels {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) uvs: Vec<[f32; 2]>,
    pub(super) colors: Vec<acacia_core::Color>,
    pub(super) indices: Vec<u32>,
}

/// The caller's channel buffers as the abi reader returned each one. A zero
/// count reads as an empty slice, which for an optional channel means absent.
struct ChannelBuffers<'a> {
    positions: Result<&'a [[f32; 3]], ArgError>,
    normals: Result<&'a [[f32; 3]], ArgError>,
    uvs: Result<&'a [[f32; 2]], ArgError>,
    colors: Result<&'a [[f32; 4]], ArgError>,
    indices: Result<&'a [u32], ArgError>,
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

/// Check the caller's buffers in a fixed order (positions, indices, then the
/// optional channels), validate the mesh they describe and encode it.
fn encode_channels(buffers: ChannelBuffers<'_>) -> Result<Vec<u8>, StatusCode> {
    let positions = non_empty(buffers.positions, "positions_ptr", "mesh positions must be non-empty")?;
    let indices = non_empty(buffers.indices, "indices_ptr", "mesh indices must be non-empty")?;
    let normals = buffers.normals.map_err(|err| report("normals_ptr", err))?;
    let uvs = buffers.uvs.map_err(|err| report("uvs_ptr", err))?;
    let colors = buffers.colors.map_err(|err| report("colors_ptr", err))?;

    let channels = MeshChannels {
        positions: positions.to_vec(),
        normals: normals.to_vec(),
        uvs: uvs.to_vec(),
        colors: colors
            .iter()
            .map(|&[r, g, b, a]| acacia_core::Color::new(r, g, b, a))
            .collect(),
        indices: indices.to_vec(),
    };
    let mesh = build_mesh_from_channels(channels).map_err(|err| {
        set_last_error(&err);
        StatusCode::InvalidArgument
    })?;
    encode_mesh(&mesh).map_err(|err| {
        set_last_error(&format!("mesh cannot be encoded: {err}"));
        StatusCode::InternalError
    })
}

/// Validate the gathered channels and assemble a renderable [`Mesh`].
///
/// Mirrors the validation the C# layer performs so the Rust boundary stays safe
/// even if called directly: positions must be non-empty, indices must be a
/// non-empty multiple of three with every value in range, and each optional
/// channel must be empty or exactly the vertex count. The vertex format is
/// derived from which channels are present; tangents are generated when both
/// normals and UVs exist so the mesh shades like an imported one.
pub(super) fn build_mesh_from_channels(channels: MeshChannels) -> Result<Mesh, String> {
    let MeshChannels {
        positions,
        normals,
        uvs,
        colors,
        indices,
    } = channels;

    let vertex_count = positions.len();
    if vertex_count == 0 {
        return Err("mesh positions must be non-empty".into());
    }
    if indices.is_empty() {
        return Err("mesh indices must be non-empty".into());
    }
    if indices.len() % 3 != 0 {
        return Err("mesh index count must be a multiple of 3".into());
    }
    if let Some(&bad) = indices.iter().find(|&&i| i as usize >= vertex_count) {
        return Err(format!("mesh index {bad} out of range for {vertex_count} vertices"));
    }
    if !normals.is_empty() && normals.len() != vertex_count {
        return Err("mesh normals must be empty or match the vertex count".into());
    }
    if !uvs.is_empty() && uvs.len() != vertex_count {
        return Err("mesh uvs must be empty or match the vertex count".into());
    }
    if !colors.is_empty() && colors.len() != vertex_count {
        return Err("mesh colors must be empty or match the vertex count".into());
    }

    let has_normals = !normals.is_empty();
    let has_uvs = !uvs.is_empty();
    let vertex_format = match (has_normals, has_uvs) {
        (true, true) => MeshVertexAttributes::PositionNormalUV,
        (true, false) => MeshVertexAttributes::PositionNormal,
        _ => MeshVertexAttributes::Position,
    };

    let tangents = if has_normals && has_uvs {
        generate_tangents(&positions, &normals, &uvs, &indices)
    } else {
        Vec::new()
    };
    let uv_sets = if has_uvs { vec![uvs.clone()] } else { Vec::new() };
    let bounds = bounds_from_positions(&positions);

    Ok(acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        tangents,
        indices,
        bounds,
        vertex_format,
        lods: Vec::new(),
    }))
}

/// Create a renderable mesh asset from caller-supplied vertex data and register
/// it with the world's `AssetServer` under the UUID at `asset_id_ptr`.
///
/// `positions_ptr`/`vertex_count` are required and describe the position
/// channel. `indices_ptr`/`index_count` are required and form a triangle list
/// (CCW = front face). The `normals_ptr`, `uvs_ptr`, and `colors_ptr` channels
/// are optional: pass a zero count to omit one, otherwise its count must equal
/// `vertex_count`. The vertex format is derived from which optional channels
/// are present.
///
/// # Safety
///
/// Each channel pointer points to its count of readable elements, or its count
/// is 0: `vertex_count` `[f32; 3]` at `positions_ptr`, `normal_count` `[f32; 3]`
/// at `normals_ptr`, `uv_count` `[f32; 2]` at `uvs_ptr`, `color_count`
/// `[f32; 4]` at `colors_ptr` and `index_count` `u32` at `indices_ptr`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_create_from_data(
    asset_id_ptr: IdIn<'_>,
    positions_ptr: *const f32,
    vertex_count: u32,
    normals_ptr: *const f32,
    normal_count: u32,
    uvs_ptr: *const f32,
    uv_count: u32,
    colors_ptr: *const f32,
    color_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let asset_id = match required(asset_id_ptr) {
            Ok(bytes) => asset_id(bytes),
            Err(err) => return report("asset_id_ptr", err),
        };
        let buffers = ChannelBuffers {
            // SAFETY: C# passes `positions_ptr` as `vertex_count` readable `[f32; 3]` positions.
            positions: unsafe { slice(positions_ptr.cast::<[f32; 3]>(), vertex_count) },
            // SAFETY: C# passes `normals_ptr` as `normal_count` readable `[f32; 3]` normals.
            normals: unsafe { slice(normals_ptr.cast::<[f32; 3]>(), normal_count) },
            // SAFETY: C# passes `uvs_ptr` as `uv_count` readable `[f32; 2]` uvs.
            uvs: unsafe { slice(uvs_ptr.cast::<[f32; 2]>(), uv_count) },
            // SAFETY: C# passes `colors_ptr` as `color_count` readable `[f32; 4]` colors.
            colors: unsafe { slice(colors_ptr.cast::<[f32; 4]>(), color_count) },
            // SAFETY: C# passes `indices_ptr` as `index_count` readable `u32` indices.
            indices: unsafe { slice(indices_ptr, index_count) },
        };
        let encoded = match encode_channels(buffers) {
            Ok(encoded) => encoded,
            Err(status) => return status,
        };

        match read_resource_optional::<AssetServer, _>(|server| {
            let handle = server.load_from_bytes::<Mesh>(asset_id, &encoded);
            if handle.state() == acacia_core::AssetState::Failed {
                set_last_error("failed to register mesh with AssetServer");
                return StatusCode::InternalError;
            }
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("AssetServer resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Replace the geometry of an existing script-created mesh asset in place.
///
/// The new vertex data is encoded and pushed through
/// [`AssetServer::perform_reload`], which emits `AssetEvent::Reloaded`; the
/// render layer evicts the cached GPU mesh and re-uploads it next frame, and
/// frustum-cull bounds refresh automatically because culling reads the CPU
/// handle. The asset id must already be registered (e.g. via
/// [`acacia_mesh_create_from_data`]); updating a released or unknown id fails
/// loudly.
///
/// # Safety
///
/// Identical buffer contract to [`acacia_mesh_create_from_data`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_update_from_data(
    asset_id_ptr: IdIn<'_>,
    positions_ptr: *const f32,
    vertex_count: u32,
    normals_ptr: *const f32,
    normal_count: u32,
    uvs_ptr: *const f32,
    uv_count: u32,
    colors_ptr: *const f32,
    color_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let asset_id = match required(asset_id_ptr) {
            Ok(bytes) => asset_id(bytes),
            Err(err) => return report("asset_id_ptr", err),
        };
        let buffers = ChannelBuffers {
            // SAFETY: C# passes `positions_ptr` as `vertex_count` readable `[f32; 3]` positions.
            positions: unsafe { slice(positions_ptr.cast::<[f32; 3]>(), vertex_count) },
            // SAFETY: C# passes `normals_ptr` as `normal_count` readable `[f32; 3]` normals.
            normals: unsafe { slice(normals_ptr.cast::<[f32; 3]>(), normal_count) },
            // SAFETY: C# passes `uvs_ptr` as `uv_count` readable `[f32; 2]` uvs.
            uvs: unsafe { slice(uvs_ptr.cast::<[f32; 2]>(), uv_count) },
            // SAFETY: C# passes `colors_ptr` as `color_count` readable `[f32; 4]` colors.
            colors: unsafe { slice(colors_ptr.cast::<[f32; 4]>(), color_count) },
            // SAFETY: C# passes `indices_ptr` as `index_count` readable `u32` indices.
            indices: unsafe { slice(indices_ptr, index_count) },
        };
        let encoded = match encode_channels(buffers) {
            Ok(encoded) => encoded,
            Err(status) => return status,
        };

        match read_resource_optional::<AssetServer, _>(|server| {
            // perform_reload silently no-ops on an unknown id, so reject up front to
            // make use-after-release loud.
            if server.get_handle::<Mesh>(asset_id).is_none() {
                set_last_error("cannot update mesh: asset id is not registered");
                return StatusCode::InvalidArgument;
            }
            match server.perform_reload(asset_id, &encoded) {
                Ok(()) => StatusCode::Ok,
                Err(err) => {
                    set_last_error(&format!("{err}"));
                    StatusCode::InternalError
                }
            }
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("AssetServer resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Release a script-created mesh asset: drop its CPU entry and emit the
/// `Removed` event the GPU mesh cache evicts on. The caller must detach the mesh
/// from any renderer first. After release the id is no longer registered, so a
/// later [`acacia_mesh_update_from_data`] on it fails loudly.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_release(asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let asset_id = match required(asset_id_ptr) {
            Ok(bytes) => asset_id(bytes),
            Err(err) => return report("asset_id_ptr", err),
        };

        match read_resource_optional::<AssetServer, _>(|server| {
            if !server.release(asset_id) {
                set_last_error("cannot release mesh: asset id is not registered");
                return StatusCode::InvalidArgument;
            }
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("AssetServer resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
