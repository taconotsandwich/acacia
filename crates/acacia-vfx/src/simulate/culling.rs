// ---------------------------------------------------------------------------
// Camera-derived LOD distance and frustum visibility
// ---------------------------------------------------------------------------

/// What an emitter simulates under when no camera can be resolved: no LOD
/// distance (full spawn rate) and visible (never frozen by the culling policy).
///
/// Headless runs, unit tests, and worlds whose cameras are all disabled must
/// behave exactly as they did before any camera was consulted, so "unknown"
/// resolves to "do not reduce and do not cull" rather than to a guess.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
const NO_CAMERA: (Option<f32>, bool) = (None, true);

/// Radius of an emitter's bounding sphere: the distance from the emitter's
/// world position to its farthest live particle.
///
/// Zero for an emitter with no live particles, which reduces the visibility
/// test to a point test on the emitter itself. Local-space particles are
/// measured from the emitter origin they are stored relative to. `f32::max`
/// drops `NaN`, so a particle whose position went non-finite cannot poison
/// the radius.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn emitter_bounding_radius<V: SimVec>(core: &EmitterCore<V>, world_pos: V) -> f32 {
    let origin = if core.local { V::zero() } else { world_pos };
    core.particles
        .positions()
        .iter()
        // `ParticleVec` has no `Sub`; negate-and-add is how the simulation
        // takes vector differences too.
        .map(|position| (*position + origin * -1.0).length())
        .fold(0.0, f32::max)
}

/// A conservative radius around a GPU emitter that every particle of
/// `effect` stays within, for frustum culling an emitter whose particle
/// positions live in device memory.
///
/// The shape extent plus the farthest a particle can travel at its top speed
/// under its gravity over its longest life. Any op that can push a particle
/// further than that (forces, velocity offsets, noise, inherited velocity)
/// makes the bound unbounded, so such an emitter is never culled. World-space
/// particles left behind by a moving emitter can fall outside the bound.
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
fn gpu_effect_bound_radius(effect: &CompiledEffect) -> f32 {
    let Some(shape) = effect.shape.extent() else {
        return f32::INFINITY;
    };
    if !effect.ops.inherit_initial.is_empty() {
        return f32::INFINITY;
    }
    let mut gravity = 0.0f32;
    for op in &effect.ops.ops {
        match &op.op {
            Op::Gravity { acceleration } => match acceleration.as_constant() {
                Some(acceleration) => gravity += acceleration.length(),
                None => return f32::INFINITY,
            },
            Op::Force { .. }
            | Op::VelocityOffset { .. }
            | Op::Noise { .. }
            | Op::InheritCurrent { .. } => return f32::INFINITY,
            _ => {}
        }
    }
    let (Some(speed), Some(life)) = (
        effect.initial.speed.max_abs(&effect.luts),
        effect.max_lifetime,
    ) else {
        return f32::INFINITY;
    };
    let radius = shape.abs() + speed * life + 0.5 * gravity * life * life;
    if radius.is_finite() {
        radius
    } else {
        f32::INFINITY
    }
}

/// The active 3D camera reduced to what the particle simulation needs: the
/// world position LOD distances are measured from, and the frustum emitters are
/// tested against.
#[cfg(feature = "particles3d")]
pub(crate) struct CameraView3D {
    position: Vec3,
    frustum: Frustum,
}

#[cfg(feature = "particles3d")]
impl CameraView3D {
    /// Resolve the camera particle LOD and culling are measured against: the
    /// highest-priority enabled [`Camera3D`] that also has a world transform.
    ///
    /// Deliberately the same selection rule as
    /// [`acacia_render3d::frustum_cull_system`], so an emitter is culled against
    /// the very camera the mesh renderers are culled against.
    pub(crate) fn resolve<'a>(
        cameras: impl IntoIterator<Item = (&'a Camera3D, &'a GlobalTransform3D)>,
    ) -> Option<Self> {
        let (camera, transform) = cameras
            .into_iter()
            .max_by_key(|(camera, _)| camera.priority)?;
        Some(Self {
            position: transform.position,
            frustum: camera.frustum(transform),
        })
    }
}

/// LOD distance and frustum visibility for one 3D emitter whose bounding sphere
/// is `center` (its world position) with `radius` (see
/// [`emitter_bounding_radius`]).
#[cfg(feature = "particles3d")]
pub(crate) fn emitter_lod_inputs_3d(
    view: Option<&CameraView3D>,
    center: Vec3,
    radius: f32,
) -> (Option<f32>, bool) {
    let Some(view) = view else {
        return NO_CAMERA;
    };
    (
        Some((center - view.position).length()),
        view.frustum.contains_sphere(center, radius),
    )
}

/// The camera views that can see a 2D emitter this frame.
#[cfg(feature = "particles2d")]
pub(crate) struct CameraView2D {
    views: Vec<(u32, Vec2, Option<Rect2>)>,
}

#[cfg(feature = "particles2d")]
impl CameraView2D {
    pub(crate) fn resolve(
        cameras: impl IntoIterator<Item = (Entity, Camera2D, GlobalTransform2D)>,
        screen: Option<&ScreenSize>,
        ppu: Option<&PixelsPerUnit>,
        targets: Option<&acacia_gpu::RenderTextureRegistry>,
    ) -> Option<Self> {
        let ppu = ppu.copied().unwrap_or_default();
        let views: Vec<_> = cameras.into_iter().map(|(_, camera, transform)| {
            let target = if camera.target_texture == 0 {
                screen.copied()
            } else {
                // SAFETY: the camera names a slot; the registry checks its generation.
                let handle: acacia_gpu::Handle<acacia_gpu::RenderTexture> = unsafe {
                    acacia_gpu::Handle::from_bits(camera.target_texture)
                };
                targets.and_then(|targets| targets.get(handle))
                    .map(|target| ScreenSize { width: target.width, height: target.height })
            };
            (camera.culling_mask, transform.position,
                target.map(|size| viewport_rect(&camera, transform.position, &size, &ppu)))
        }).collect();
        (!views.is_empty()).then_some(Self { views })
    }
}

#[cfg(feature = "particles2d")]
pub(crate) fn emitter_lod_inputs_2d(
    view: Option<&CameraView2D>,
    center: Vec2,
    radius: f32,
    layers: u32,
) -> (Option<f32>, bool) {
    let Some(view) = view else {
        return NO_CAMERA;
    };
    let mut distance: Option<f32> = None;
    let mut visible = false;
    for (mask, position, viewport) in &view.views {
        if mask & layers == 0 {
            continue;
        }
        let candidate = center.distance(*position);
        distance = Some(distance.map_or(candidate, |current| current.min(candidate)));
        visible |= viewport.as_ref().is_none_or(|rect| circle_overlaps_rect(rect, center, radius));
    }
    (distance, visible)
}

/// Whether the circle `(center, radius)` overlaps `rect`, by measuring the
/// closest point of the rect to the circle's center.
///
/// Written out rather than widening the circle into a [`Rect2`] and calling
/// [`Rect2::intersects`], which is a strict (open) overlap test: a zero-radius
/// emitter — one that has not spawned yet — would degenerate to an empty rect
/// and test as off-screen even when it sits under the camera.
#[cfg(feature = "particles2d")]
fn circle_overlaps_rect(rect: &Rect2, center: Vec2, radius: f32) -> bool {
    let closest = center.clamp(rect.min, rect.max);
    (center - closest).length_squared() <= radius * radius
}
