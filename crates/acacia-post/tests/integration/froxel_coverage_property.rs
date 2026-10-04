//! Property: the froxel grid covers the full view frustum.
//!
//! Every point in the view frustum maps to exactly one froxel cell; no cell
//! is skipped and none extends outside the frustum. Verified by sampling the
//! frustum at a grid of world (view-space) positions and asserting each maps
//! to a valid, unique froxel index.
//!
//! The froxel math lives in `shaders/common/froxel.wgsl`; this test mirrors
//! its `world_to_froxel` and `froxel_linear_index` functions in Rust so the
//! algorithm itself is exercised on the CPU.
//!
//! Coverage strategy: walk the (x, y, z) froxel grid, transform each cell's
//! *center* back to a screen-uv + view-space-z, then run `world_to_froxel`
//! and assert it maps back to the same cell coordinates. This proves
//!
//! (a) every cell is reachable from a point inside the frustum, and
//! (b) the mapping `point -> froxel index` is a function (each point yields
//!     exactly one index, and the index is unique across the cell set).

use glam::{UVec3, Vec3};

/// Rust port of `world_to_froxel(screen_uv, view_z, params)`.
///
/// Matches `shaders/common/froxel.wgsl::world_to_froxel`:
/// ```wgsl
/// let grid_xy = vec2<u32>(screen_uv * vec2<f32>(params.grid_size.xy));
/// let t = log((-view_z) / params.near) / log(params.far / params.near);
/// let grid_z = u32(clamp(t * f32(params.grid_size.z), 0.0, f32(params.grid_size.z - 1u)));
/// return vec3<u32>(grid_xy, grid_z);
/// ```
fn world_to_froxel(screen_uv: (f32, f32), view_z: f32, grid: UVec3, near: f32, far: f32) -> UVec3 {
    let grid_x = (screen_uv.0 * grid.x as f32) as u32;
    let grid_y = (screen_uv.1 * grid.y as f32) as u32;

    let t = ((-view_z) / near).ln() / (far / near).ln();
    let grid_z = (t * grid.z as f32).clamp(0.0, (grid.z - 1) as f32) as u32;

    UVec3::new(grid_x, grid_y, grid_z)
}

/// Rust port of `froxel_linear_index(coord, grid_size)`.
///
/// Matches `shaders/common/froxel.wgsl::froxel_linear_index`:
/// ```wgsl
/// return coord.z * grid_size.x * grid_size.y + coord.y * grid_size.x + coord.x;
/// ```
fn froxel_linear_index(coord: UVec3, grid: UVec3) -> u32 {
    coord.z * grid.x * grid.y + coord.y * grid.x + coord.x
}

/// Compute the screen-uv (x, y) and view-space z for the *center* of froxel
/// `(ix, iy, iz)`. This is the inverse of `world_to_froxel` applied at cell
/// centers, mirroring the shader's `froxel_to_world` for the depth axis
/// (exponential distribution) and a simple uv split for XY.
fn froxel_cell_center(coord: UVec3, grid: UVec3, near: f32, far: f32) -> ((f32, f32), f32) {
    let u = (coord.x as f32 + 0.5) / grid.x as f32;
    let v = (coord.y as f32 + 0.5) / grid.y as f32;
    let depth_slice = (coord.z as f32 + 0.5) / grid.z as f32;
    let linear_depth = near * (far / near).powf(depth_slice);
    let view_z = -linear_depth;
    ((u, v), view_z)
}

#[test]
fn every_cell_center_round_trips_to_its_own_index() {
    // The default volumetric grid from VolumetricConfig is 160 x 90 x 64.
    // Test a smaller grid here for speed but use the same depth slicing
    // shape (exponential between near and far).
    let grid = UVec3::new(16, 9, 8);
    let near = 0.1f32;
    let far = 100.0f32;

    let cells = (grid.x * grid.y * grid.z) as usize;
    let mut seen = vec![false; cells];

    for ix in 0..grid.x {
        for iy in 0..grid.y {
            for iz in 0..grid.z {
                let coord = UVec3::new(ix, iy, iz);
                let ((u, v), z) = froxel_cell_center(coord, grid, near, far);
                let mapped = world_to_froxel((u, v), z, grid, near, far);
                assert_eq!(
                    mapped, coord,
                    "cell ({ix}, {iy}, {iz}) round-tripped to {mapped:?}"
                );

                let idx = froxel_linear_index(mapped, grid) as usize;
                assert!(
                    idx < cells,
                    "index {idx} out of bounds (grid has {cells} cells)"
                );
                assert!(
                    !seen[idx],
                    "froxel linear index {idx} collision (already seen)"
                );
                seen[idx] = true;
            }
        }
    }

    assert!(
        seen.iter().all(|&hit| hit),
        "not every froxel cell was reached: {} of {cells} unseen",
        seen.iter().filter(|&&v| !v).count()
    );
}

#[test]
fn off_center_samples_inside_a_cell_stay_in_that_cell() {
    // For each cell, sample 8 sub-positions near the cell center (within a
    // safe fraction of the cell width) and assert they all map back to the
    // same cell. Tests stability of the discretisation away from boundaries.
    let grid = UVec3::new(8, 4, 4);
    let near = 0.5f32;
    let far = 200.0f32;

    let du_safe = 0.25 / grid.x as f32;
    let dv_safe = 0.25 / grid.y as f32;
    let dz_frac = 0.25; // fraction of the cell's depth-slice

    for ix in 0..grid.x {
        for iy in 0..grid.y {
            for iz in 0..grid.z {
                let coord = UVec3::new(ix, iy, iz);
                let ((u, v), z) = froxel_cell_center(coord, grid, near, far);

                // Compute the cell's depth-slice extents in linear depth.
                let slice_lo = (iz as f32) / grid.z as f32;
                let slice_hi = (iz as f32 + 1.0) / grid.z as f32;
                let z_lo = -(near * (far / near).powf(slice_lo));
                let z_hi = -(near * (far / near).powf(slice_hi));
                // Offset by dz_frac of the slice extent (clamped well inside).
                let z_offset = (z_hi - z_lo) * dz_frac;

                for &du in &[-du_safe, 0.0, du_safe] {
                    for &dv in &[-dv_safe, 0.0, dv_safe] {
                        for &dz in &[-z_offset, 0.0, z_offset] {
                            let uv = (u + du, v + dv);
                            let zo = z + dz;
                            let m = world_to_froxel(uv, zo, grid, near, far);
                            assert_eq!(
                                m, coord,
                                "sub-sample ({u},{v},{z}) + ({du},{dv},{dz}) \
                                 -> {m:?} expected {coord:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn frustum_corner_uv_maps_to_grid_xy_extent() {
    // (0, 0) screen-uv should map to grid (0, 0, *). (1 - eps, 1 - eps)
    // should map to (grid.x - 1, grid.y - 1, *). Validates the XY axis is
    // covered up to the grid extent.
    let grid = UVec3::new(160, 90, 64);
    let near = 0.1f32;
    let far = 100.0f32;
    let z = -10.0f32;

    let corner_lo = world_to_froxel((0.0, 0.0), z, grid, near, far);
    assert_eq!(corner_lo.x, 0);
    assert_eq!(corner_lo.y, 0);

    let eps = 1.0 / 4096.0;
    let corner_hi = world_to_froxel((1.0 - eps, 1.0 - eps), z, grid, near, far);
    assert_eq!(
        corner_hi.x,
        grid.x - 1,
        "got {} expected {}",
        corner_hi.x,
        grid.x - 1
    );
    assert_eq!(
        corner_hi.y,
        grid.y - 1,
        "got {} expected {}",
        corner_hi.y,
        grid.y - 1
    );
}

#[test]
fn linear_index_strictly_increases_along_z_axis() {
    // For a fixed (x, y) we expect monotonic linear-index increases as
    // z grows -- this is a direct consequence of the layout formula.
    let grid = UVec3::new(8, 8, 8);
    for ix in 0..grid.x {
        for iy in 0..grid.y {
            let mut prev = None::<u32>;
            for iz in 0..grid.z {
                let idx = froxel_linear_index(UVec3::new(ix, iy, iz), grid);
                if let Some(p) = prev {
                    assert!(idx > p, "non-monotone: idx={idx} prev={p}");
                }
                prev = Some(idx);
            }
        }
    }
}

#[test]
fn keep_glam_import_used() {
    // Vec3 isn't used in the asserts directly; keep this trivial usage so
    // the import stays linted-clean for downstream changes.
    let v = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(v.length_squared(), 14.0);
}
