/// Bytes per froxel cell: `vec4<f32>` = 16 bytes.
const BYTES_PER_CELL: u64 = 16;

/// Byte size of the WGSL `ShadowUniforms` struct used by the scatter shader.
/// Matches the Rust `ShadowBuffer` struct in `acacia-render::shadow` (5488
/// bytes). Used to size the zeroed fallback buffer when shadow infrastructure
/// is absent.
const SHADOW_UNIFORMS_BYTES: usize = 5488;

/// GPU-side `FroxelParams` matching the WGSL struct in `shaders/common/froxel.wgsl`.
///
/// WGSL uniform layout:
///   - `grid_size: vec3<u32>` at offset 0 (size 12, align 16).
///   - `near: f32` at offset 12 (packs into the vec3 trailing slot).
///   - `far: f32` at offset 16.
///   - 12 bytes padding so `inv_proj: mat4x4<f32>` lands at offset 32 (align 16).
///   - `inv_proj: mat4x4<f32>` at offsets 32..96.
///   - `viewport_size: vec2<f32>` at offset 96.
///   - `_padding: vec2<f32>` at offset 104.
///   - Total: 112 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FroxelParamsGpu {
    grid_size: [u32; 3],
    near: f32,
    far: f32,
    _pad0: [f32; 3],
    inv_proj: [f32; 16],
    viewport_size: [f32; 2],
    _padding: [f32; 2],
}

const _: () = assert!(std::mem::size_of::<FroxelParamsGpu>() == 112);

/// GPU-side `VolumetricParams` matching `volumetric_scatter.wgsl`.
/// FroxelParams (112) + inv_view mat4x4 (64) + 4 trailing f32 scalars (16) =
/// 192 bytes. `shadow_enabled` is a 0.0/1.0 float so the shader can branch
/// without exposing a bool through the uniform interface.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VolumetricParamsGpu {
    froxel: FroxelParamsGpu,
    inv_view: [f32; 16],
    density: f32,
    scattering: f32,
    absorption: f32,
    shadow_enabled: f32,
}

const _: () = assert!(std::mem::size_of::<VolumetricParamsGpu>() == 192);

/// GPU-side `IntegrateParams` matching `volumetric_integrate.wgsl`. Just a
/// FroxelParams (112 bytes).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IntegrateParamsGpu {
    froxel: FroxelParamsGpu,
}

const _: () = assert!(std::mem::size_of::<IntegrateParamsGpu>() == 112);

/// Resolve the active camera's projection matrix and near/far planes, mirroring
/// `active_camera_projection` in `ssao.rs`/`ssr.rs`.
fn active_camera_projection(world: &World) -> (Mat4, f32, f32) {
    let mut selected: Option<(i32, Mat4, f32, f32)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, _)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((
            camera.priority,
            camera.projection_matrix(),
            camera.near(),
            camera.far(),
        ));
    });

    selected
        .map(|(_, proj, near, far)| (proj, near, far))
        .unwrap_or((Mat4::IDENTITY, 0.1, 100.0))
}

/// Resolve the active camera's view matrix (or identity if no camera is
/// configured). Used by the scatter pass to convert view-space froxel
/// positions to world-space for shadow projection.
fn active_camera_view(world: &World) -> Mat4 {
    let mut selected: Option<(i32, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((camera.priority, camera.view_matrix(transform)));
    });

    selected.map(|(_, view)| view).unwrap_or(Mat4::IDENTITY)
}

/// Build the scatter shader source by inlining the `#import` directives so
/// `wgpu::ShaderSource::Wgsl` can compile it without a preprocessor crate.
///
/// When `clustered` is true the `CLUSTERED_LIGHTS` define is set, which keeps
/// the Forward+ cluster bindings and selects the clustered local-light path.
fn scatter_shader_source(clustered: bool) -> String {
    let constants = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl"));
    let froxel = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/froxel.wgsl"));
    let scatter = include_str!(concat!(
        env!("OUT_DIR"),
        "/shaders/post/volumetric_scatter.wgsl"
    ));
    let defines: &[&str] = if clustered {
        &["CLUSTERED_LIGHTS"]
    } else {
        &[]
    };
    inline_imports(scatter, &[constants, froxel], defines)
}

/// Build the integrate shader source by inlining the `#import` directives.
fn integrate_shader_source() -> String {
    let froxel = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/froxel.wgsl"));
    let integrate = include_str!(concat!(
        env!("OUT_DIR"),
        "/shaders/post/volumetric_integrate.wgsl"
    ));
    inline_imports(integrate, &[froxel], &[])
}

/// Source for the prepass that copies the Forward+ params storage buffer into a
/// uniform-capable buffer. No imports/ifdefs to resolve.
fn cluster_params_shader_source() -> String {
    include_str!(concat!(
        env!("OUT_DIR"),
        "/shaders/post/volumetric_cluster_params.wgsl"
    ))
    .to_string()
}

/// Byte size of the WGSL `ForwardPlusParams` struct (12 * u32 = 48 bytes),
/// matching `ForwardPlusParamsGpu` in `acacia-material::forward_plus`.
const FORWARD_PLUS_PARAMS_BYTES: u64 = 48;

/// Strip `#import` lines from `root`, prepend the imported sources, and resolve
/// `#ifdef`/`#else`/`#endif` blocks against `defines`. Each import is only
/// included once (the WGSL preprocessor uses include-guards, but our manual
/// inlining only adds each helper file once here so this is equivalent for our
/// two-shader setup). Only the simple single-symbol `#ifdef` form used by these
/// shaders is supported; nested conditionals are handled via a boolean stack.
fn inline_imports(root: &str, imports: &[&str], defines: &[&str]) -> String {
    let mut out = String::new();
    for src in imports {
        out.push_str(src);
        out.push('\n');
    }
    // Per-#ifdef frame: `symbol_matched` records whether the guarded symbol is
    // defined; `active` is the live flag for the current branch. `#else` flips
    // `active` to the negation of `symbol_matched`. Nesting is handled by AND-ing
    // all frames' `active` flags.
    struct Frame {
        symbol_matched: bool,
        active: bool,
    }
    let mut stack: Vec<Frame> = Vec::new();
    let parents_active = |stack: &[Frame]| stack.iter().all(|f| f.active);
    for line in root.lines() {
        let trimmed = line.trim_start();
        if let Some(symbol) = trimmed.strip_prefix("#ifdef ") {
            let matched = defines.contains(&symbol.trim());
            stack.push(Frame {
                symbol_matched: matched,
                active: matched,
            });
            continue;
        }
        if trimmed == "#else" {
            if let Some(frame) = stack.last_mut() {
                frame.active = !frame.symbol_matched;
            }
            continue;
        }
        if trimmed == "#endif" {
            stack.pop();
            continue;
        }
        if !parents_active(&stack) {
            continue;
        }
        if trimmed.starts_with("#import") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}
