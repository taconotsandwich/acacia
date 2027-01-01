use acacia_app::RenderLayerMask;
use acacia_core::{AssetRef, Matrix4x4, MeshRef, Vector4};
use acacia_gpu::engine::{ComputeShaderRef, compute_kernel_to_parts};
use acacia_gpu::{ComputeKernel, TextureFormat};

use crate::culling::CullingResults;
use crate::error::RenderGraphError;
use crate::material::{Material, MaterialPassTag};

use super::handles::GraphTextureHandle;

/// Sizing policy for a transient [`crate::RenderGraph`] texture.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum GraphTextureSize {
    /// Fraction of the camera render viewport (`1.0` = full viewport, `0.5` = half).
    ViewportRelative { scale: f32 },
    /// Fraction of the native output viewport, independent of render scale.
    OutputRelative { scale: f32 },
    /// Match another texture's dimensions scaled by `scale`.
    Matching { reference: GraphTextureHandle, scale: f32 },
    /// Absolute pixel dimensions.
    Fixed { width: u32, height: u32 },
}

impl Default for GraphTextureSize {
    fn default() -> Self {
        Self::ViewportRelative { scale: 1.0 }
    }
}

/// Descriptor for a transient texture created via [`crate::RenderGraph::create_texture`].
#[derive(Debug, Clone, PartialEq)]
pub struct GraphTextureDesc {
    name: String,
    format: TextureFormat,
    size: GraphTextureSize,
    mip_levels: u32,
    sample_count: u32,
    clear_color: Option<Vector4>,
}

impl GraphTextureDesc {
    /// Create a descriptor for a full-viewport, single-mip, single-sample texture.
    pub fn new(name: impl Into<String>, format: TextureFormat) -> Self {
        Self {
            name: name.into(),
            format,
            size: GraphTextureSize::ViewportRelative { scale: 1.0 },
            mip_levels: 1,
            sample_count: 1,
            clear_color: None,
        }
    }

    /// Set the texture sizing policy.
    #[must_use]
    pub fn with_size(mut self, size: GraphTextureSize) -> Self {
        self.size = size;
        self
    }

    /// Set the mip level count (must be at least `1`; MSAA textures require `1`).
    #[must_use]
    pub fn with_mip_levels(mut self, mip_levels: u32) -> Self {
        self.mip_levels = mip_levels;
        self
    }

    /// Set the MSAA sample count (`1`, `2`, `4`, or `8`).
    #[must_use]
    pub fn with_sample_count(mut self, sample_count: u32) -> Self {
        self.sample_count = sample_count;
        self
    }

    /// Set an optional default clear color applied when a pass writes this texture without loading.
    /// The texture holds these numbers after the clear: they are linear and may exceed `1`.
    /// [`acacia_core::Color::to_linear`] gives those of a color.
    #[must_use]
    pub fn with_clear_color(mut self, clear_color: Option<Vector4>) -> Self {
        self.clear_color = clear_color;
        self
    }

    /// Resource name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Texture pixel or depth format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Texture sizing policy.
    pub fn size(&self) -> GraphTextureSize {
        self.size
    }

    /// Number of mip levels.
    pub fn mip_levels(&self) -> u32 {
        self.mip_levels
    }

    /// MSAA sample count.
    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    /// Optional default clear color, linear.
    pub fn clear_color(&self) -> Option<Vector4> {
        self.clear_color
    }
}

/// Descriptor for a transient buffer created via [`crate::RenderGraph::create_buffer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphBufferDesc {
    name: String,
    size: u64,
}

impl GraphBufferDesc {
    /// Create a descriptor for a storage buffer of `size` bytes.
    pub fn new(name: impl Into<String>, size: u64) -> Self {
        Self {
            name: name.into(),
            size,
        }
    }

    /// Resource name in the graph.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Buffer size in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }
}

/// Primitive assembly topology for [`DrawMeshDesc`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PrimitiveTopology {
    #[default]
    TriangleList = 0,
    TriangleStrip = 1,
    LineList = 2,
    LineStrip = 3,
    PointList = 4,
}

/// Draw sorting policy for [`RendererListDesc`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum RenderSortCriteria {
    /// The order of opaque geometry: by pipeline and material, near first.
    #[default]
    CommonOpaque = 0,
    /// The order of transparent geometry: far first.
    CommonTransparent = 1,
    FrontToBack = 2,
    BackToFront = 3,
    /// The order the renderers were collected in.
    None = 4,
}

/// Optional fixed-function raster state overrides applied to a renderer list.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RenderStateBlock {
    depth_test: Option<bool>,
    depth_write: Option<bool>,
    double_sided: Option<bool>,
    color_write: Option<bool>,
    depth_bias: Option<i32>,
    depth_bias_slope_scale: Option<f32>,
    stencil_reference: Option<u32>,
}

impl RenderStateBlock {
    /// Create an empty state override block (inherits all material states).
    pub const fn new() -> Self {
        Self {
            depth_test: None,
            depth_write: None,
            double_sided: None,
            color_write: None,
            depth_bias: None,
            depth_bias_slope_scale: None,
            stencil_reference: None,
        }
    }

    /// Override whether depth testing is enabled.
    #[must_use]
    pub const fn with_depth_test(mut self, enabled: bool) -> Self {
        self.depth_test = Some(enabled);
        self
    }

    /// Override whether depth writes are enabled.
    #[must_use]
    pub const fn with_depth_write(mut self, enabled: bool) -> Self {
        self.depth_write = Some(enabled);
        self
    }

    /// Override whether back-face culling is disabled.
    #[must_use]
    pub const fn with_double_sided(mut self, enabled: bool) -> Self {
        self.double_sided = Some(enabled);
        self
    }

    /// Override whether color channels are written (`false` disables color writes).
    #[must_use]
    pub const fn with_color_write(mut self, enabled: bool) -> Self {
        self.color_write = Some(enabled);
        self
    }

    /// Override the constant depth bias.
    #[must_use]
    pub const fn with_depth_bias(mut self, bias: i32) -> Self {
        self.depth_bias = Some(bias);
        self
    }

    /// Override the slope-scaled depth bias.
    #[must_use]
    pub const fn with_depth_bias_slope_scale(mut self, slope_scale: f32) -> Self {
        self.depth_bias_slope_scale = Some(slope_scale);
        self
    }

    /// Override the stencil reference value.
    #[must_use]
    pub const fn with_stencil_reference(mut self, reference: u32) -> Self {
        self.stencil_reference = Some(reference);
        self
    }

    pub const fn depth_test(&self) -> Option<bool> {
        self.depth_test
    }

    pub const fn depth_write(&self) -> Option<bool> {
        self.depth_write
    }

    pub const fn double_sided(&self) -> Option<bool> {
        self.double_sided
    }

    pub const fn color_write(&self) -> Option<bool> {
        self.color_write
    }

    pub const fn depth_bias(&self) -> Option<i32> {
        self.depth_bias
    }

    pub const fn depth_bias_slope_scale(&self) -> Option<f32> {
        self.depth_bias_slope_scale
    }

    pub const fn stencil_reference(&self) -> Option<u32> {
        self.stencil_reference
    }
}

/// Descriptor for clearing attachments in a raster pass.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClearDesc {
    color: Option<Vector4>,
    depth: Option<f32>,
}

impl ClearDesc {
    /// Create an empty clear descriptor.
    pub const fn new() -> Self {
        Self {
            color: None,
            depth: None,
        }
    }

    /// Set the numbers the pass's color outputs hold after the clear. They are linear and may
    /// exceed `1`.
    #[must_use]
    pub const fn with_color(mut self, color: Vector4) -> Self {
        self.color = Some(color);
        self
    }

    /// Set the depth clear value for the pass's depth output (`0.0..=1.0`).
    #[must_use]
    pub const fn with_depth(mut self, depth: f32) -> Self {
        self.depth = Some(depth);
        self
    }

    pub const fn color(&self) -> Option<Vector4> {
        self.color
    }

    pub const fn depth(&self) -> Option<f32> {
        self.depth
    }
}

/// Descriptor for a fullscreen texture blit, optionally shaded with a material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlitDesc {
    source: GraphTextureHandle,
    destination: GraphTextureHandle,
    tint: Vector4,
    material: Option<AssetRef<Material>>,
    pass_index: u32,
}

impl BlitDesc {
    /// Create a tint-free fullscreen blit from `source` to `destination`.
    pub const fn new(source: GraphTextureHandle, destination: GraphTextureHandle) -> Self {
        Self {
            source,
            destination,
            tint: Vector4::ONE,
            material: None,
            pass_index: 0,
        }
    }

    /// Multiply sampled pixels by `tint`, whose numbers are linear and may
    /// exceed `1`. A material with a `tint`, `color` or `base_color` property
    /// reads the same numbers there.
    #[must_use]
    pub const fn with_tint(mut self, tint: Vector4) -> Self {
        self.tint = tint;
        self
    }

    /// Shade the fullscreen blit with `material`.
    #[must_use]
    pub const fn with_material(mut self, material: AssetRef<Material>) -> Self {
        self.material = Some(material);
        self
    }

    /// Select the material pass index to execute when a material is bound.
    #[must_use]
    pub const fn with_pass_index(mut self, pass_index: u32) -> Self {
        self.pass_index = pass_index;
        self
    }

    pub const fn source(&self) -> GraphTextureHandle {
        self.source
    }

    pub const fn destination(&self) -> GraphTextureHandle {
        self.destination
    }

    /// The linear factor sampled pixels are multiplied by.
    pub const fn tint(&self) -> Vector4 {
        self.tint
    }

    pub const fn material(&self) -> Option<AssetRef<Material>> {
        self.material
    }

    pub const fn pass_index(&self) -> u32 {
        self.pass_index
    }
}

/// Descriptor for a separable Gaussian blur from `source` into `destination`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlurDesc {
    source: GraphTextureHandle,
    destination: GraphTextureHandle,
    sigma: f32,
}

impl BlurDesc {
    /// Create a Gaussian blur descriptor with standard deviation `sigma` in pixels.
    pub const fn new(source: GraphTextureHandle, destination: GraphTextureHandle, sigma: f32) -> Self {
        Self {
            source,
            destination,
            sigma,
        }
    }

    /// Set the Gaussian blur sigma in pixels.
    #[must_use]
    pub const fn with_sigma(mut self, sigma: f32) -> Self {
        self.sigma = sigma;
        self
    }

    pub const fn source(&self) -> GraphTextureHandle {
        self.source
    }

    pub const fn destination(&self) -> GraphTextureHandle {
        self.destination
    }

    pub const fn sigma(&self) -> f32 {
        self.sigma
    }
}

/// Descriptor for drawing scene renderers matching a [`MaterialPassTag`].
#[derive(Debug, Clone, PartialEq)]
pub struct RendererListDesc {
    pass_tag: MaterialPassTag,
    sort_criteria: RenderSortCriteria,
    culling_mask: Option<RenderLayerMask>,
    override_material: Option<AssetRef<Material>>,
    override_material_pass_index: u32,
    override_state: Option<RenderStateBlock>,
    view_matrix: Option<Matrix4x4>,
    projection_matrix: Option<Matrix4x4>,
    culling_results: Option<Box<CullingResults>>,
}

impl RendererListDesc {
    /// Create a renderer list targeting geometry tagged with `pass_tag`.
    pub fn new(pass_tag: MaterialPassTag) -> Self {
        Self {
            pass_tag,
            sort_criteria: RenderSortCriteria::CommonOpaque,
            culling_mask: None,
            override_material: None,
            override_material_pass_index: 0,
            override_state: None,
            view_matrix: None,
            projection_matrix: None,
            culling_results: None,
        }
    }

    /// Set draw sorting criteria.
    #[must_use]
    pub fn with_sort_criteria(mut self, sort_criteria: RenderSortCriteria) -> Self {
        self.sort_criteria = sort_criteria;
        self
    }

    /// Override the active camera's layer culling mask.
    #[must_use]
    pub fn with_culling_mask(mut self, culling_mask: RenderLayerMask) -> Self {
        self.culling_mask = Some(culling_mask);
        self
    }

    /// Render every matched mesh using the override material asset.
    #[must_use]
    pub fn with_override_material(mut self, material: AssetRef<Material>) -> Self {
        self.override_material = Some(material);
        self
    }

    /// Select which pass index of the override material to execute.
    #[must_use]
    pub fn with_override_material_pass_index(mut self, pass_index: u32) -> Self {
        self.override_material_pass_index = pass_index;
        self
    }

    /// Override fixed-function raster state for draws in this list.
    #[must_use]
    pub fn with_override_state(mut self, state: RenderStateBlock) -> Self {
        self.override_state = Some(state);
        self
    }

    /// Override the camera view matrix for draws in this list.
    #[must_use]
    pub fn with_view_matrix(mut self, view_matrix: Matrix4x4) -> Self {
        self.view_matrix = Some(view_matrix);
        self
    }

    /// Override the camera projection matrix for draws in this list.
    #[must_use]
    pub fn with_projection_matrix(mut self, projection_matrix: Matrix4x4) -> Self {
        self.projection_matrix = Some(projection_matrix);
        self
    }

    /// Filter draws in this list to the visible entity set in `culling_results`.
    #[must_use]
    pub fn with_culling_results(mut self, culling_results: CullingResults) -> Self {
        self.culling_results = Some(Box::new(culling_results));
        self
    }

    pub fn pass_tag(&self) -> &MaterialPassTag {
        &self.pass_tag
    }

    pub fn sort_criteria(&self) -> RenderSortCriteria {
        self.sort_criteria
    }

    pub fn culling_mask(&self) -> Option<RenderLayerMask> {
        self.culling_mask
    }

    pub fn override_material(&self) -> Option<AssetRef<Material>> {
        self.override_material
    }

    pub fn override_material_pass_index(&self) -> u32 {
        self.override_material_pass_index
    }

    pub fn override_state(&self) -> Option<RenderStateBlock> {
        self.override_state
    }

    pub fn view_matrix(&self) -> Option<Matrix4x4> {
        self.view_matrix
    }

    pub fn projection_matrix(&self) -> Option<Matrix4x4> {
        self.projection_matrix
    }

    pub fn culling_results(&self) -> Option<&CullingResults> {
        self.culling_results.as_deref()
    }
}

/// Descriptor for drawing a single mesh with a material and world transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawMeshDesc {
    mesh: MeshRef,
    material: AssetRef<Material>,
    transform: Matrix4x4,
    submesh_index: u32,
    pass_index: u32,
    instance_count: u32,
    topology: PrimitiveTopology,
}

impl DrawMeshDesc {
    /// Create a draw descriptor for `mesh` shaded by `material` at `transform`.
    pub const fn new(mesh: MeshRef, material: AssetRef<Material>, transform: Matrix4x4) -> Self {
        Self {
            mesh,
            material,
            transform,
            submesh_index: 0,
            pass_index: 0,
            instance_count: 1,
            topology: PrimitiveTopology::TriangleList,
        }
    }

    /// Select the submesh index to draw.
    #[must_use]
    pub const fn with_submesh_index(mut self, submesh_index: u32) -> Self {
        self.submesh_index = submesh_index;
        self
    }

    /// Select the material pass index to execute.
    #[must_use]
    pub const fn with_pass_index(mut self, pass_index: u32) -> Self {
        self.pass_index = pass_index;
        self
    }

    /// Set the instance count (must be at least `1`).
    #[must_use]
    pub const fn with_instance_count(mut self, instance_count: u32) -> Self {
        self.instance_count = instance_count;
        self
    }

    /// Set the primitive assembly topology.
    #[must_use]
    pub const fn with_topology(mut self, topology: PrimitiveTopology) -> Self {
        self.topology = topology;
        self
    }

    pub const fn mesh(&self) -> MeshRef {
        self.mesh
    }

    pub const fn material(&self) -> AssetRef<Material> {
        self.material
    }

    pub const fn transform(&self) -> Matrix4x4 {
        self.transform
    }

    pub const fn submesh_index(&self) -> u32 {
        self.submesh_index
    }

    pub const fn pass_index(&self) -> u32 {
        self.pass_index
    }

    pub const fn instance_count(&self) -> u32 {
        self.instance_count
    }

    pub const fn topology(&self) -> PrimitiveTopology {
        self.topology
    }
}

/// Descriptor for dispatching a compute shader kernel inside a compute pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputeDispatchDesc {
    pub(crate) shader: u64,
    kernel: ComputeKernel,
    groups_x: u32,
    groups_y: u32,
    groups_z: u32,
}

impl ComputeDispatchDesc {
    /// Create a dispatch of `kernel`, a kernel of `shader`, over
    /// `(groups_x, groups_y, groups_z)` workgroups.
    pub fn new(
        shader: &impl ComputeShaderRef,
        kernel: ComputeKernel,
        groups_x: u32,
        groups_y: u32,
        groups_z: u32,
    ) -> Self {
        Self::from_bits(shader.compute_shader_bits(), kernel, [groups_x, groups_y, groups_z])
    }

    pub(crate) const fn from_bits(shader: u64, kernel: ComputeKernel, groups: [u32; 3]) -> Self {
        let [groups_x, groups_y, groups_z] = groups;
        Self {
            shader,
            kernel,
            groups_x,
            groups_y,
            groups_z,
        }
    }

    /// Why this dispatch cannot run in any pass, if it cannot.
    pub(crate) fn check(&self) -> Result<(), RenderGraphError> {
        if self.shader == 0 {
            return Err(RenderGraphError::InvalidHandle);
        }
        if compute_kernel_to_parts(self.kernel).0 != self.shader {
            return Err(RenderGraphError::ForeignKernel);
        }
        if self.groups_x == 0 || self.groups_y == 0 || self.groups_z == 0 {
            return Err(RenderGraphError::InvalidWorkgroups {
                x: self.groups_x,
                y: self.groups_y,
                z: self.groups_z,
            });
        }
        Ok(())
    }

    /// Override workgroup count along X.
    #[must_use]
    pub fn with_groups_x(mut self, groups_x: u32) -> Self {
        self.groups_x = groups_x;
        self
    }

    /// Override workgroup count along Y.
    #[must_use]
    pub fn with_groups_y(mut self, groups_y: u32) -> Self {
        self.groups_y = groups_y;
        self
    }

    /// Override workgroup count along Z.
    #[must_use]
    pub fn with_groups_z(mut self, groups_z: u32) -> Self {
        self.groups_z = groups_z;
        self
    }

    pub fn kernel(&self) -> ComputeKernel {
        self.kernel
    }

    pub fn groups_x(&self) -> u32 {
        self.groups_x
    }

    pub fn groups_y(&self) -> u32 {
        self.groups_y
    }

    pub fn groups_z(&self) -> u32 {
        self.groups_z
    }
}
