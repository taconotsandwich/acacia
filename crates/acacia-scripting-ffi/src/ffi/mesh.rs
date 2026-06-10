//! Creation of mesh assets from script code.
//!
//! Two entry points sit side by side here:
//!
//! * [`acacia_mesh_create_primitive`] builds a built-in shape (cube, plane,
//!   sphere, capsule) with no caller-supplied geometry.
//! * [`acacia_mesh_create_from_data`] / [`acacia_mesh_update_from_data`] /
//!   [`acacia_mesh_release`] back the generic `Mesh.Create`/`Update`/`Release`
//!   C# surface: the caller feeds raw vertex channels and an index list, the
//!   engine derives the vertex format, computes bounds, encodes the ACM2 binary
//!   format, and registers the result with the world's [`AssetServer`] under a
//!   script-supplied [`AssetId`]. A `MeshFilter3D` referencing that id resolves
//!   and renders just like a mesh loaded from the asset catalog.
//!
//! `Update` routes through [`AssetServer::perform_reload`] so the existing
//! reload fan-out (GPU cache invalidation, frustum-cull bounds refresh) applies
//! with no extra wiring. `Release` drops the CPU asset entry and emits the
//! `Removed` event the GPU mesh cache already evicts on; using a released id
//! afterwards fails loudly.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::StatusCode;

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_mesh::{
    capsule_mesh, cube_mesh, encode_mesh, generate_tangents, plane_mesh, sphere_mesh, BoundingBox,
    Mesh, VertexFormat,
};

pub const PRIMITIVE_KIND_CUBE: u8 = 0;
pub const PRIMITIVE_KIND_PLANE: u8 = 1;
pub const PRIMITIVE_KIND_SPHERE: u8 = 2;
pub const PRIMITIVE_KIND_CAPSULE: u8 = 3;

/// Build a primitive [`Mesh`] for the given kind. `param0`/`param1` carry
/// subdivision counts for the kinds that take them (sphere sectors/rings,
/// capsule sectors/half-stacks) and are ignored for cube/plane.
fn build_primitive(kind: u8, param0: u32, param1: u32) -> Option<Mesh> {
    match kind {
        PRIMITIVE_KIND_CUBE => Some(cube_mesh()),
        PRIMITIVE_KIND_PLANE => Some(plane_mesh()),
        PRIMITIVE_KIND_SPHERE => Some(sphere_mesh(param0.max(3), param1.max(2))),
        PRIMITIVE_KIND_CAPSULE => Some(capsule_mesh(param0.max(3), param1.max(1))),
        _ => None,
    }
}

/// Build a primitive mesh and register it with the world's `AssetServer` under
/// the UUID at `asset_id_ptr`, so script code can reference it by `AssetId`.
///
/// `kind` selects the primitive (0=cube, 1=plane, 2=sphere, 3=capsule).
/// `param0`/`param1` are subdivision counts for sphere (sectors, rings) and
/// capsule (sectors, half_stacks); they are ignored for cube and plane.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 readable bytes holding the mesh UUID
/// (big-endian, matching `uuid::Uuid::as_bytes`). Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_create_primitive(
    kind: u8,
    param0: u32,
    param1: u32,
    asset_id_ptr: *const u8,
) -> StatusCode {
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let asset_id = AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()));

    let Some(mesh) = build_primitive(kind, param0, param1) else {
        set_last_error("unknown primitive kind");
        return StatusCode::InvalidArgument;
    };
    let encoded = encode_mesh(&mesh);

    match with_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer resource not found");
            return StatusCode::InternalError;
        };
        let handle = server.load_from_bytes::<Mesh>(asset_id, &encoded);
        if handle.state() == acacia_loader::HandleState::Failed {
            set_last_error("failed to register primitive mesh with AssetServer");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// The vertex channels supplied by a `Mesh.Create`/`Update` call, gathered from
/// the raw FFI pointers into owned `Vec`s. Each optional channel is either empty
/// or exactly `positions.len()` long.
struct MeshChannels {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

/// Read `count` little-endian `[f32; N]` tuples from `ptr`. Returns an empty
/// `Vec` when `count` is zero (and `ptr` may then be null).
///
/// # Safety
///
/// When `count > 0`, `ptr` must point to `count * N` readable, properly aligned
/// `f32` values.
unsafe fn read_f32_tuples<const N: usize>(ptr: *const f32, count: usize) -> Vec<[f32; N]> {
    if count == 0 {
        return Vec::new();
    }
    let flat = unsafe { std::slice::from_raw_parts(ptr, count * N) };
    flat.chunks_exact(N)
        .map(|chunk| {
            let mut out = [0.0f32; N];
            out.copy_from_slice(chunk);
            out
        })
        .collect()
}

/// Compute an axis-aligned bounding box over `positions`. `positions` must be
/// non-empty (validated before this is called).
fn compute_bounds(positions: &[[f32; 3]]) -> BoundingBox {
    let mut min = positions[0];
    let mut max = positions[0];
    for p in &positions[1..] {
        for axis in 0..3 {
            if p[axis] < min[axis] {
                min[axis] = p[axis];
            }
            if p[axis] > max[axis] {
                max[axis] = p[axis];
            }
        }
    }
    BoundingBox { min, max }
}

/// Validate the gathered channels and assemble a renderable [`Mesh`].
///
/// Mirrors the validation the C# layer performs so the Rust boundary stays safe
/// even if called directly: positions must be non-empty, indices must be a
/// non-empty multiple of three with every value in range, and each optional
/// channel must be empty or exactly the vertex count. The vertex format is
/// derived from which channels are present; tangents are generated when both
/// normals and UVs exist so the mesh shades like an imported one.
fn build_mesh_from_channels(channels: MeshChannels) -> Result<Mesh, String> {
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
        return Err(format!(
            "mesh index {bad} out of range for {vertex_count} vertices"
        ));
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
        (true, true) => VertexFormat::PositionNormalUv,
        (true, false) => VertexFormat::PositionNormal,
        _ => VertexFormat::Position,
    };

    let tangents = if has_normals && has_uvs {
        generate_tangents(&positions, &normals, &uvs, &indices)
    } else {
        Vec::new()
    };
    let uv_sets = if has_uvs {
        vec![uvs.clone()]
    } else {
        Vec::new()
    };
    let bounds = compute_bounds(&positions);

    Ok(Mesh {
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
    })
}

/// Read 16 UUID bytes (big-endian, matching `uuid::Uuid::as_bytes`) at `ptr`.
///
/// # Safety
///
/// `ptr` must point to 16 readable bytes and must not be null.
unsafe fn asset_id_from_ptr(ptr: *const u8) -> AssetId {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, 16) };
    AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()))
}

/// Create a renderable mesh asset from caller-supplied vertex data and register
/// it with the world's `AssetServer` under the UUID at `asset_id_ptr`.
///
/// `positions_ptr`/`vertex_count` are required and describe the position
/// channel. `indices_ptr`/`index_count` are required and form a triangle list
/// (CCW = front face). The `normals_ptr`, `uvs_ptr`, and `colors_ptr` channels
/// are optional: pass a null pointer with a zero count to omit one, otherwise
/// its count must equal `vertex_count`. The vertex format is derived from which
/// optional channels are present.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 readable UUID bytes. Each non-null channel
/// pointer must point to the documented number of elements (`vertex_count`
/// `[f32; 3]` for positions/normals, `vertex_count` `[f32; 2]` for uvs,
/// `vertex_count` `[f32; 4]` for colors, `index_count` `u32` for indices).
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_create_from_data(
    asset_id_ptr: *const u8,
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
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return StatusCode::InvalidArgument;
    }
    if positions_ptr.is_null() || vertex_count == 0 {
        set_last_error("mesh positions must be non-empty");
        return StatusCode::InvalidArgument;
    }
    if indices_ptr.is_null() || index_count == 0 {
        set_last_error("mesh indices must be non-empty");
        return StatusCode::InvalidArgument;
    }

    let channels = unsafe {
        MeshChannels {
            positions: read_f32_tuples::<3>(positions_ptr, vertex_count as usize),
            normals: read_f32_tuples::<3>(normals_ptr, normal_count as usize),
            uvs: read_f32_tuples::<2>(uvs_ptr, uv_count as usize),
            colors: read_f32_tuples::<4>(colors_ptr, color_count as usize),
            indices: if index_count == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(indices_ptr, index_count as usize).to_vec()
            },
        }
    };

    let mesh = match build_mesh_from_channels(channels) {
        Ok(mesh) => mesh,
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidArgument;
        }
    };
    let encoded = encode_mesh(&mesh);
    let asset_id = unsafe { asset_id_from_ptr(asset_id_ptr) };

    match with_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer resource not found");
            return StatusCode::InternalError;
        };
        let handle = server.load_from_bytes::<Mesh>(asset_id, &encoded);
        if handle.state() == acacia_loader::HandleState::Failed {
            set_last_error("failed to register mesh with AssetServer");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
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
/// Identical pointer contract to [`acacia_mesh_create_from_data`].
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_mesh_update_from_data(
    asset_id_ptr: *const u8,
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
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return StatusCode::InvalidArgument;
    }
    if positions_ptr.is_null() || vertex_count == 0 {
        set_last_error("mesh positions must be non-empty");
        return StatusCode::InvalidArgument;
    }
    if indices_ptr.is_null() || index_count == 0 {
        set_last_error("mesh indices must be non-empty");
        return StatusCode::InvalidArgument;
    }

    let channels = unsafe {
        MeshChannels {
            positions: read_f32_tuples::<3>(positions_ptr, vertex_count as usize),
            normals: read_f32_tuples::<3>(normals_ptr, normal_count as usize),
            uvs: read_f32_tuples::<2>(uvs_ptr, uv_count as usize),
            colors: read_f32_tuples::<4>(colors_ptr, color_count as usize),
            indices: std::slice::from_raw_parts(indices_ptr, index_count as usize).to_vec(),
        }
    };

    let mesh = match build_mesh_from_channels(channels) {
        Ok(mesh) => mesh,
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidArgument;
        }
    };
    let encoded = encode_mesh(&mesh);
    let asset_id = unsafe { asset_id_from_ptr(asset_id_ptr) };

    match with_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer resource not found");
            return StatusCode::InternalError;
        };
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
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Release a script-created mesh asset: drop its CPU entry and emit the
/// `Removed` event the GPU mesh cache evicts on. The caller must detach the mesh
/// from any renderer first. After release the id is no longer registered, so a
/// later [`acacia_mesh_update_from_data`] on it fails loudly.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 readable UUID bytes and must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_release(asset_id_ptr: *const u8) -> StatusCode {
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return StatusCode::InvalidArgument;
    }
    let asset_id = unsafe { asset_id_from_ptr(asset_id_ptr) };

    match with_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer resource not found");
            return StatusCode::InternalError;
        };
        if !server.release(asset_id) {
            set_last_error("cannot release mesh: asset id is not registered");
            return StatusCode::InvalidArgument;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_loader::{AssetServer, HandleState};
    use acacia_mesh::MeshLoader;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(MeshLoader);
        world.insert_resource(server);
        world
    }

    #[test]
    fn create_primitive_registers_renderable_mesh() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status =
            unsafe { acacia_mesh_create_primitive(PRIMITIVE_KIND_CUBE, 0, 0, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let asset_id = AssetId::from_uuid(id);
        let server = world.get_resource::<AssetServer>().unwrap();
        let handle = server.get_handle::<Mesh>(asset_id).expect("handle exists");
        assert_eq!(handle.state(), HandleState::Loaded);
        let mesh = handle.get().expect("mesh loaded");
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.index_count(), 36);

        clear_world_ptr();
    }

    #[test]
    fn create_primitive_sphere_uses_subdivisions() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status =
            unsafe { acacia_mesh_create_primitive(PRIMITIVE_KIND_SPHERE, 16, 8, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let handle = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .expect("handle exists");
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().vertex_count(), (16 + 1) * (8 + 1));

        clear_world_ptr();
    }

    #[test]
    fn create_primitive_rejects_unknown_kind() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe { acacia_mesh_create_primitive(99, 0, 0, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn create_primitive_rejects_null_pointer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let status =
            unsafe { acacia_mesh_create_primitive(PRIMITIVE_KIND_CUBE, 0, 0, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    // -- generic Mesh.Create / Update / Release ----------------------------

    /// A minimal single-triangle position+normal+uv mesh used by the
    /// create/update/release tests.
    fn triangle() -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>) {
        let positions = vec![
            0.0, 0.0, 0.0, // v0
            1.0, 0.0, 0.0, // v1
            0.0, 2.0, 0.0, // v2
        ];
        let normals = vec![
            0.0, 0.0, 1.0, //
            0.0, 0.0, 1.0, //
            0.0, 0.0, 1.0, //
        ];
        let uvs = vec![
            0.0, 0.0, //
            1.0, 0.0, //
            0.0, 1.0, //
        ];
        let indices = vec![0u32, 1, 2];
        (positions, normals, uvs, indices)
    }

    unsafe fn create_triangle(asset_bytes: &[u8; 16]) -> StatusCode {
        let (positions, normals, uvs, indices) = triangle();
        unsafe {
            acacia_mesh_create_from_data(
                asset_bytes.as_ptr(),
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                3,
                uvs.as_ptr(),
                3,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                indices.len() as u32,
            )
        }
    }

    #[test]
    fn create_from_data_round_trips_geometry_and_bounds() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let handle = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .expect("handle exists");
        assert_eq!(handle.state(), HandleState::Loaded);
        let mesh = handle.get().expect("mesh loaded");
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.vertex_format, VertexFormat::PositionNormalUv);
        // Bounds are computed engine-side from the supplied positions.
        assert_eq!(mesh.bounds.min, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.bounds.max, [1.0, 2.0, 0.0]);

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_derives_vertex_format_from_channels() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        // Positions only -> VertexFormat::Position.
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1, 2];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        let server = world.get_resource::<AssetServer>().unwrap();
        let mesh = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(mesh.vertex_format, VertexFormat::Position);
        assert!(mesh.normals.is_empty());
        assert!(mesh.uvs.is_empty());

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_round_trips_per_vertex_colors() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let (positions, normals, uvs, indices) = triangle();
        let colors = vec![
            1.0, 0.0, 0.0, 1.0, //
            0.0, 1.0, 0.0, 1.0, //
            0.0, 0.0, 1.0, 1.0, //
        ];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                3,
                uvs.as_ptr(),
                3,
                colors.as_ptr(),
                3,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let mesh = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(mesh.colors.len(), 3);
        assert_eq!(mesh.colors[2], [0.0, 0.0, 1.0, 1.0]);

        clear_world_ptr();
    }

    #[test]
    fn update_from_data_replaces_geometry_in_place() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        // A larger quad (4 verts, 6 indices) with different bounds.
        let positions = vec![
            -1.0, -1.0, 0.0, //
            3.0, -1.0, 0.0, //
            3.0, 5.0, 0.0, //
            -1.0, 5.0, 0.0, //
        ];
        let normals = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let uvs = vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let indices = vec![0u32, 1, 2, 2, 3, 0];
        let status = unsafe {
            acacia_mesh_update_from_data(
                bytes.as_ptr(),
                positions.as_ptr(),
                4,
                normals.as_ptr(),
                4,
                uvs.as_ptr(),
                4,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                6,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let mesh = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .unwrap()
            .get()
            .unwrap();
        // Content changed in place: the same handle now holds the quad.
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.index_count(), 6);
        // Bounds auto-updated from the new positions.
        assert_eq!(mesh.bounds.min, [-1.0, -1.0, 0.0]);
        assert_eq!(mesh.bounds.max, [3.0, 5.0, 0.0]);

        clear_world_ptr();
    }

    #[test]
    fn update_emits_reloaded_event_but_recreate_does_not() {
        use acacia_loader::AssetEvent;

        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let asset_id = AssetId::from_uuid(id);
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        // Drain creation events so we observe only what follows.
        let _ = server.drain_events();

        // Re-running create with the SAME id dedups (load_from_bytes returns the
        // existing handle WITHOUT reloading): no Reloaded event.
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);
        let after_recreate = server.drain_events();
        assert!(
            !after_recreate
                .iter()
                .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id)),
            "re-create must not emit Reloaded"
        );

        // Update goes through perform_reload, which DOES emit Reloaded.
        assert_eq!(unsafe { create_update_triangle(&bytes) }, StatusCode::Ok);
        let after_update = server.drain_events();
        assert!(
            after_update
                .iter()
                .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id)),
            "update must emit Reloaded via perform_reload"
        );

        clear_world_ptr();
    }

    #[test]
    fn release_evicts_and_makes_use_after_fail() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let asset_id = AssetId::from_uuid(id);
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        let status = unsafe { acacia_mesh_release(bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        // The CPU entry is gone after release.
        let server = world.get_resource::<AssetServer>().unwrap();
        assert!(server.get_handle::<Mesh>(asset_id).is_none());

        // Use-after-release of Update fails loudly.
        let update_status = unsafe { create_update_triangle(&bytes) };
        assert_eq!(update_status, StatusCode::InvalidArgument);

        // Releasing an unknown id also fails loudly.
        let second_release = unsafe { acacia_mesh_release(bytes.as_ptr()) };
        assert_eq!(second_release, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn resident_count_tracks_script_mesh_create_and_release() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        // The exact dogfood scenario for finding #43: script meshes are minted
        // by Mesh.Create and must be observable for leak detection.
        let count = || unsafe {
            crate::ffi::asset::acacia_asset_resident_count("Mesh".as_ptr(), "Mesh".len() as i32)
        };

        assert_eq!(count(), 0);

        let ids: Vec<[u8; 16]> = (0..4).map(|_| uuid::Uuid::new_v4().into_bytes()).collect();
        for (i, bytes) in ids.iter().enumerate() {
            assert_eq!(unsafe { create_triangle(bytes) }, StatusCode::Ok);
            assert_eq!(count(), (i + 1) as i32, "count rises by one per Create");
        }

        // Releasing meshes drops the resident count one-for-one.
        for (i, bytes) in ids.iter().enumerate() {
            assert_eq!(
                unsafe { acacia_mesh_release(bytes.as_ptr()) },
                StatusCode::Ok
            );
            assert_eq!(
                count(),
                (ids.len() - i - 1) as i32,
                "count falls by one per Release"
            );
        }

        assert_eq!(count(), 0);

        clear_world_ptr();
    }

    unsafe fn create_update_triangle(asset_bytes: &[u8; 16]) -> StatusCode {
        let (positions, normals, uvs, indices) = triangle();
        unsafe {
            acacia_mesh_update_from_data(
                asset_bytes.as_ptr(),
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                3,
                uvs.as_ptr(),
                3,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                indices.len() as u32,
            )
        }
    }

    #[test]
    fn create_from_data_rejects_out_of_range_index() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1, 9]; // 9 >= 3 vertices
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .is_none());

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_rejects_non_multiple_of_three_indices() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1]; // 2 indices, not a triangle
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                2,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_rejects_mismatched_optional_channel() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let normals = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0]; // 2 normals for 3 verts
        let indices = vec![0u32, 1, 2];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                2,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn update_unknown_id_fails_loudly() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // Never created.
        let status = unsafe { create_update_triangle(&bytes) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    // -- determinism goldens ----------------------------------------------

    #[test]
    fn build_mesh_encodes_deterministically_for_fixed_input() {
        let (positions, normals, uvs, indices) = triangle();
        let to_channels = || MeshChannels {
            positions: positions
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
            normals: normals
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
            uvs: uvs.chunks_exact(2).map(|c| [c[0], c[1]]).collect(),
            colors: Vec::new(),
            indices: indices.clone(),
        };
        let first = encode_mesh(&build_mesh_from_channels(to_channels()).unwrap());
        let second = encode_mesh(&build_mesh_from_channels(to_channels()).unwrap());
        assert_eq!(first, second, "same input must encode to identical bytes");
    }

    #[test]
    fn two_create_calls_store_identical_bytes() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id_a = uuid::Uuid::new_v4().into_bytes();
        let id_b = uuid::Uuid::new_v4().into_bytes();
        assert_eq!(unsafe { create_triangle(&id_a) }, StatusCode::Ok);
        assert_eq!(unsafe { create_triangle(&id_b) }, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let mesh_a = server
            .get_handle::<Mesh>(AssetId::from_uuid(uuid::Uuid::from_bytes(id_a)))
            .unwrap()
            .get()
            .unwrap();
        let mesh_b = server
            .get_handle::<Mesh>(AssetId::from_uuid(uuid::Uuid::from_bytes(id_b)))
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(encode_mesh(&mesh_a), encode_mesh(&mesh_b));

        clear_world_ptr();
    }
}
