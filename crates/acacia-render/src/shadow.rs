use acacia_ecs::Resource;
use glam::{Mat4, Vec3, Vec4};

pub const MAX_CASCADES: usize = 4;
pub const MAX_LOCAL_SHADOW_SLOTS: usize = 64;
pub const POINT_SHADOW_FACE_COUNT: u32 = 6;
pub const LOCAL_SHADOW_NEAR_PLANE: f32 = 0.05;

/// Build-time capability flag: whether the device supports multiview render
/// passes (`Features::MULTIVIEW`).
///
/// Seeded into the world from `GpuDevice::supports_multiview()` before the
/// render graph is built, so shadow/lighting features can choose the multiview
/// cascade-array path vs the single-atlas fallback path *at graph-build time*
/// without reaching for the (non-`Clone`, sometimes-absent) `GpuDevice`.
/// Defaults to `false` when the resource is missing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MultiviewSupport(pub bool);

impl Resource for MultiviewSupport {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    Low,
    Medium,
    High,
    Ultra,
}

/// Configuration for cascaded shadow mapping.
#[derive(Debug, Clone)]
pub struct ShadowConfig {
    /// Quality tier used as a preset source for defaults and editor diagnostics.
    pub quality: ShadowQuality,
    /// Number of cascades (1..=4).
    pub cascade_count: u32,
    /// Shadow atlas texture size in pixels (width and height).
    pub atlas_size: u32,
    /// Maximum camera-space distance covered by shadows.
    pub max_distance: f32,
    /// Constant depth bias to reduce shadow acne.
    pub depth_bias: f32,
    /// Slope-scaled depth bias.
    pub slope_bias: f32,
    /// World-space receiver normal offset used when sampling shadows.
    pub normal_bias: f32,
    /// PCF filter radius in texels. Zero means one comparison sample.
    pub filter_radius: u32,
    /// Blend factor between logarithmic and uniform cascade splits.
    /// 0.0 = fully uniform, 1.0 = fully logarithmic.
    pub cascade_split_lambda: f32,
}

impl Default for ShadowConfig {
    fn default() -> Self {
        Self {
            quality: ShadowQuality::Medium,
            cascade_count: 2,
            atlas_size: 2048,
            max_distance: 1000.0,
            depth_bias: 0.005,
            slope_bias: 1.5,
            normal_bias: 0.02,
            filter_radius: 1,
            cascade_split_lambda: 0.5,
        }
    }
}

impl Resource for ShadowConfig {}

/// Persistent shadow atlas depth texture.
#[derive(Default)]
pub struct ShadowAtlas {
    pub texture: Option<wgpu::Texture>,
    pub view: Option<wgpu::TextureView>,
}

impl Resource for ShadowAtlas {}

/// Per-cascade rendering data computed each frame.
#[derive(Debug, Clone, Copy)]
pub struct CascadeData {
    /// Light-space view-projection matrix for this cascade.
    pub view_proj: Mat4,
    /// View-space depth at which this cascade ends.
    pub split_depth: f32,
    /// Atlas region: x, y, width, height in pixels.
    pub viewport: [u32; 4],
    /// Atlas UV transform: x, y, width, height in normalized texture space.
    pub uv_rect: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalShadowKind {
    Spot,
    PointFace,
}

/// Per local-light shadow map data computed each frame. Spot lights use one
/// slot; point lights use six consecutive face slots.
#[derive(Debug, Clone, Copy)]
pub struct LocalShadowData {
    pub view_proj: Mat4,
    /// Atlas region: x, y, width, height in pixels.
    pub viewport: [u32; 4],
    /// Atlas UV transform: x, y, width, height in normalized texture space.
    pub uv_rect: [f32; 4],
    pub light_index: u32,
    pub face_index: u32,
    pub kind: LocalShadowKind,
}

/// Per-frame shadow state computed from the camera and directional light.
pub struct ShadowState {
    pub cascades: Vec<CascadeData>,
    pub local_shadows: Vec<LocalShadowData>,
    pub light_direction: Vec3,
}

impl Default for ShadowState {
    fn default() -> Self {
        Self {
            cascades: Vec::new(),
            local_shadows: Vec::new(),
            light_direction: Vec3::NEG_Y,
        }
    }
}

impl Resource for ShadowState {}

/// GPU-uploadable shadow uniform buffer.
/// Layout must match the WGSL `ShadowUniforms` struct.
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct ShadowBuffer {
    pub light_vp: [[[f32; 4]; 4]; MAX_CASCADES],
    pub cascade_uv_rects: [[f32; 4]; MAX_CASCADES],
    pub split_depths: [f32; MAX_CASCADES],
    pub cascade_count: u32,
    pub local_shadow_count: u32,
    pub bias: f32,
    pub normal_bias: f32,
    pub filter_radius: u32,
    /// When `1`, directional cascades live in the `shadow_cascades`
    /// `texture_depth_2d_array` (one cascade per array layer, multiview path).
    /// When `0`, cascades are tiled into the `shadow_atlas` `texture_depth_2d`
    /// (fallback path) and `cascade_uv_rects` selects each cascade's tile.
    pub use_cascade_array: u32,
    pub _padding: [u32; 2],
    pub local_light_vp: [[[f32; 4]; 4]; MAX_LOCAL_SHADOW_SLOTS],
    pub local_uv_rects: [[f32; 4]; MAX_LOCAL_SHADOW_SLOTS],
}

const _: () = assert!(
    std::mem::size_of::<ShadowBuffer>() == 5488,
    "ShadowBuffer must be exactly 5488 bytes for GPU upload"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowAtlasLayout {
    pub atlas_size: u32,
    pub tile_size: u32,
    pub columns: u32,
    pub rows: u32,
}

pub fn compute_shadow_atlas_layout(atlas_size: u32, tile_count: u32) -> ShadowAtlasLayout {
    let atlas_size = atlas_size.max(1);
    let tile_count = tile_count.max(1);
    let columns = ceil_sqrt_u32(tile_count).max(1);
    let rows = tile_count.div_ceil(columns).max(1);
    let grid_extent = columns.max(rows);
    let tile_size = (atlas_size / grid_extent).max(1);

    ShadowAtlasLayout {
        atlas_size,
        tile_size,
        columns,
        rows,
    }
}

pub fn shadow_tile_viewport(layout: ShadowAtlasLayout, tile_index: u32) -> [u32; 4] {
    let column = tile_index % layout.columns;
    let row = tile_index / layout.columns;
    [
        column * layout.tile_size,
        row * layout.tile_size,
        layout.tile_size,
        layout.tile_size,
    ]
}

pub fn shadow_tile_uv_rect(layout: ShadowAtlasLayout, tile_index: u32) -> [f32; 4] {
    let [x, y, w, h] = shadow_tile_viewport(layout, tile_index);
    let atlas_size = layout.atlas_size as f32;
    [
        x as f32 / atlas_size,
        y as f32 / atlas_size,
        w as f32 / atlas_size,
        h as f32 / atlas_size,
    ]
}

fn ceil_sqrt_u32(value: u32) -> u32 {
    let root = (value as f32).sqrt().ceil() as u32;
    while root.saturating_mul(root) < value {
        return root + 1;
    }
    root
}

/// Compute cascade split depths using a log/uniform blend.
///
/// Returns `count + 1` split values (including near and far).
/// `lambda` = 0.0 gives uniform splits, `lambda` = 1.0 gives logarithmic splits.
pub fn compute_cascade_splits(near: f32, far: f32, count: u32, lambda: f32) -> Vec<f32> {
    let mut splits = Vec::with_capacity(count as usize + 1);
    splits.push(near);

    let ratio = far / near;
    for i in 1..=count {
        let p = i as f32 / count as f32;
        let log_split = near * ratio.powf(p);
        let uniform_split = near + (far - near) * p;
        let split = lambda * log_split + (1.0 - lambda) * uniform_split;
        splits.push(split);
    }

    splits
}

/// Compute a tight orthographic view-projection matrix for a cascade.
///
/// `light_dir` must be normalized.
/// `frustum_corners` are the 8 corners of the view frustum slice in world space.
pub fn compute_cascade_view_proj(light_dir: Vec3, frustum_corners: &[Vec3; 8]) -> Mat4 {
    // Compute center of the frustum slice
    let center = frustum_corners
        .iter()
        .copied()
        .reduce(|a, b| a + b)
        .unwrap()
        / 8.0;

    // Build light view matrix looking from center along light direction.
    // Use Z as up when light direction is nearly parallel to Y to avoid degenerate matrix.
    let up = if light_dir.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let light_view = Mat4::look_at_rh(center - light_dir * 100.0, center, up);

    // Transform corners to light view space and compute AABB
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    let mut min_y = f32::MAX;
    let mut max_y = f32::MIN;
    let mut min_z = f32::MAX;
    let mut max_z = f32::MIN;

    for corner in frustum_corners {
        let v = light_view * Vec4::new(corner.x, corner.y, corner.z, 1.0);
        min_x = min_x.min(v.x);
        max_x = max_x.max(v.x);
        min_y = min_y.min(v.y);
        max_y = max_y.max(v.y);
        min_z = min_z.min(v.z);
        max_z = max_z.max(v.z);
    }

    // Extend Z range to capture shadow casters behind the frustum
    let z_margin = (max_z - min_z) * 0.5;
    min_z -= z_margin;

    let light_proj = Mat4::orthographic_rh(min_x, max_x, min_y, max_y, min_z, max_z);

    light_proj * light_view
}

pub fn compute_spot_light_view_proj(
    position: Vec3,
    direction: Vec3,
    outer_angle: f32,
    range: f32,
) -> Mat4 {
    let direction = direction.normalize_or_zero();
    let direction = if direction.length_squared() > 0.0 {
        direction
    } else {
        Vec3::NEG_Z
    };
    let up = stable_light_up(direction);
    let view = Mat4::look_at_rh(position, position + direction, up);
    let fov_y = (outer_angle * 2.0).clamp(0.01, std::f32::consts::PI - 0.01);
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = Mat4::perspective_rh(fov_y, 1.0, LOCAL_SHADOW_NEAR_PLANE, far);
    proj * view
}

pub fn compute_point_light_view_proj(position: Vec3, face_index: u32, range: f32) -> Mat4 {
    let (direction, up) = point_shadow_face_basis(face_index);
    let view = Mat4::look_at_rh(position, position + direction, up);
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = Mat4::perspective_rh(
        std::f32::consts::FRAC_PI_2,
        1.0,
        LOCAL_SHADOW_NEAR_PLANE,
        far,
    );
    proj * view
}

pub fn point_shadow_face_index(light_to_fragment: Vec3) -> u32 {
    let abs = light_to_fragment.abs();
    if abs.x >= abs.y && abs.x >= abs.z {
        if light_to_fragment.x >= 0.0 {
            0
        } else {
            1
        }
    } else if abs.y >= abs.z {
        if light_to_fragment.y >= 0.0 {
            2
        } else {
            3
        }
    } else if light_to_fragment.z >= 0.0 {
        4
    } else {
        5
    }
}

pub fn point_shadow_face_basis(face_index: u32) -> (Vec3, Vec3) {
    match face_index % POINT_SHADOW_FACE_COUNT {
        0 => (Vec3::X, Vec3::NEG_Y),
        1 => (Vec3::NEG_X, Vec3::NEG_Y),
        2 => (Vec3::Y, Vec3::Z),
        3 => (Vec3::NEG_Y, Vec3::NEG_Z),
        4 => (Vec3::Z, Vec3::NEG_Y),
        _ => (Vec3::NEG_Z, Vec3::NEG_Y),
    }
}

fn stable_light_up(direction: Vec3) -> Vec3 {
    if direction.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn shadow_config_defaults() {
        let config = ShadowConfig::default();
        assert_eq!(config.cascade_count, 2);
        assert_eq!(config.atlas_size, 2048);
        assert_eq!(config.max_distance, 1000.0);
        assert_eq!(config.depth_bias, 0.005);
        assert_eq!(config.slope_bias, 1.5);
        assert_eq!(config.normal_bias, 0.02);
        assert_eq!(config.filter_radius, 1);
        assert_eq!(config.cascade_split_lambda, 0.5);
    }

    #[test]
    fn shadow_atlas_default_is_none() {
        let atlas = ShadowAtlas::default();
        assert!(atlas.texture.is_none());
        assert!(atlas.view.is_none());
    }

    #[test]
    fn shadow_state_default() {
        let state = ShadowState::default();
        assert!(state.cascades.is_empty());
        assert!(state.local_shadows.is_empty());
        assert_eq!(state.light_direction, Vec3::NEG_Y);
    }

    #[test]
    fn shadow_buffer_size() {
        assert_eq!(std::mem::size_of::<ShadowBuffer>(), 5488);
    }

    #[test]
    fn shadow_buffer_alignment() {
        assert_eq!(std::mem::align_of::<ShadowBuffer>(), 4);
    }

    #[test]
    fn cascade_splits_count() {
        let splits = compute_cascade_splits(0.1, 100.0, 2, 0.5);
        assert_eq!(splits.len(), 3);

        let splits = compute_cascade_splits(0.1, 100.0, 4, 0.5);
        assert_eq!(splits.len(), 5);
    }

    #[test]
    fn cascade_splits_monotonically_increasing() {
        let splits = compute_cascade_splits(0.1, 1000.0, 4, 0.5);
        for i in 1..splits.len() {
            assert!(
                splits[i] > splits[i - 1],
                "splits[{}]={} <= splits[{}]={}",
                i,
                splits[i],
                i - 1,
                splits[i - 1]
            );
        }
    }

    #[test]
    fn cascade_splits_start_and_end() {
        let near = 0.1;
        let far = 500.0;
        let splits = compute_cascade_splits(near, far, 3, 0.5);
        assert_eq!(splits[0], near);
        assert!((splits[3] - far).abs() < 1e-3);
    }

    #[test]
    fn cascade_splits_uniform_when_lambda_zero() {
        let near = 1.0;
        let far = 100.0;
        let splits = compute_cascade_splits(near, far, 3, 0.0);
        let expected_step = (far - near) / 3.0;
        for (i, &split) in splits.iter().enumerate().skip(1) {
            let expected = near + expected_step * i as f32;
            assert!(
                (split - expected).abs() < 1e-4,
                "splits[{i}]={split} expected {expected}",
            );
        }
    }

    #[test]
    fn cascade_splits_logarithmic_when_lambda_one() {
        let near = 1.0;
        let far = 1000.0;
        let splits = compute_cascade_splits(near, far, 3, 1.0);
        let ratio = far / near;
        for (i, &split) in splits.iter().enumerate().skip(1) {
            let p = i as f32 / 3.0;
            let expected = near * ratio.powf(p);
            assert!(
                (split - expected).abs() < 1e-2,
                "splits[{i}]={split} expected {expected}",
            );
        }
    }

    #[test]
    fn cascade_view_proj_produces_valid_matrix() {
        let light_dir = Vec3::new(-0.5, -1.0, -0.3).normalize();
        let corners = [
            Vec3::new(-10.0, -10.0, -1.0),
            Vec3::new(10.0, -10.0, -1.0),
            Vec3::new(-10.0, 10.0, -1.0),
            Vec3::new(10.0, 10.0, -1.0),
            Vec3::new(-20.0, -20.0, -50.0),
            Vec3::new(20.0, -20.0, -50.0),
            Vec3::new(-20.0, 20.0, -50.0),
            Vec3::new(20.0, 20.0, -50.0),
        ];

        let vp = compute_cascade_view_proj(light_dir, &corners);

        // Matrix should have non-zero determinant (invertible)
        let det = vp.determinant();
        assert!(
            det.abs() > 1e-10,
            "view-proj determinant should be non-zero, got {det}"
        );

        // All elements should be finite
        for i in 0..4 {
            for j in 0..4 {
                assert!(
                    vp.col(i)[j].is_finite(),
                    "vp[{i}][{j}] is not finite: {}",
                    vp.col(i)[j]
                );
            }
        }
    }

    #[test]
    fn cascade_view_proj_with_straight_down_light() {
        let light_dir = Vec3::NEG_Y;
        let corners = [
            Vec3::new(-5.0, -5.0, -5.0),
            Vec3::new(5.0, -5.0, -5.0),
            Vec3::new(-5.0, 5.0, -5.0),
            Vec3::new(5.0, 5.0, -5.0),
            Vec3::new(-5.0, -5.0, 5.0),
            Vec3::new(5.0, -5.0, 5.0),
            Vec3::new(-5.0, 5.0, 5.0),
            Vec3::new(5.0, 5.0, 5.0),
        ];

        let vp = compute_cascade_view_proj(light_dir, &corners);
        let det = vp.determinant();
        assert!(det.abs() > 1e-10, "determinant should be non-zero");
    }

    #[test]
    fn cascade_data_stores_viewport() {
        let data = CascadeData {
            view_proj: Mat4::IDENTITY,
            split_depth: 50.0,
            viewport: [0, 0, 1024, 1024],
            uv_rect: [0.0, 0.0, 0.5, 0.5],
        };
        assert_eq!(data.viewport[2], 1024);
        assert_eq!(data.uv_rect[2], 0.5);
        assert_eq!(data.split_depth, 50.0);
    }

    #[test]
    fn shadow_buffer_is_zeroed() {
        let buf = ShadowBuffer::zeroed();
        assert_eq!(buf.cascade_count, 0);
        assert_eq!(buf.local_shadow_count, 0);
        assert_eq!(buf.bias, 0.0);
        assert_eq!(buf.normal_bias, 0.0);
        assert_eq!(buf.filter_radius, 0);
        assert_eq!(buf.use_cascade_array, 0);
    }

    #[test]
    fn atlas_layout_places_tiles_inside_atlas() {
        let layout = compute_shadow_atlas_layout(1024, 10);
        assert_eq!(layout.columns, 4);
        assert_eq!(layout.rows, 3);
        assert_eq!(layout.tile_size, 256);

        for tile in 0..10 {
            let [x, y, w, h] = shadow_tile_viewport(layout, tile);
            assert!(x + w <= layout.atlas_size);
            assert!(y + h <= layout.atlas_size);
        }
    }

    #[test]
    fn atlas_uv_rect_matches_pixel_viewport() {
        let layout = compute_shadow_atlas_layout(1024, 4);
        let rect = shadow_tile_uv_rect(layout, 2);
        assert_eq!(rect, [0.0, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn point_shadow_face_selection_uses_major_axis() {
        assert_eq!(point_shadow_face_index(Vec3::new(5.0, 1.0, 0.0)), 0);
        assert_eq!(point_shadow_face_index(Vec3::new(-5.0, 1.0, 0.0)), 1);
        assert_eq!(point_shadow_face_index(Vec3::new(0.0, 4.0, 1.0)), 2);
        assert_eq!(point_shadow_face_index(Vec3::new(0.0, -4.0, 1.0)), 3);
        assert_eq!(point_shadow_face_index(Vec3::new(1.0, 0.0, 3.0)), 4);
        assert_eq!(point_shadow_face_index(Vec3::new(1.0, 0.0, -3.0)), 5);
    }

    #[test]
    fn local_light_view_proj_matrices_are_finite() {
        let spot_vp = compute_spot_light_view_proj(Vec3::ZERO, Vec3::NEG_Z, 0.5, 25.0);
        let point_vp = compute_point_light_view_proj(Vec3::ZERO, 0, 25.0);

        for matrix in [spot_vp, point_vp] {
            assert!(matrix.determinant().abs() > 1e-10);
            for i in 0..4 {
                for j in 0..4 {
                    assert!(matrix.col(i)[j].is_finite());
                }
            }
        }
    }
}
