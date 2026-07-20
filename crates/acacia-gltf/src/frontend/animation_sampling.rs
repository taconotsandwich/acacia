fn compute_scene_order(document: &Document) -> Vec<usize> {
    let mut visited = HashSet::new();
    let mut order = Vec::new();
    if let Some(scene) = document.default_scene() {
        for node in scene.nodes() {
            dfs_order(&node, &mut visited, &mut order);
        }
    }
    for scene in document.scenes() {
        for node in scene.nodes() {
            dfs_order(&node, &mut visited, &mut order);
        }
    }
    order
}

fn dfs_order(node: &gltf::Node, visited: &mut HashSet<usize>, order: &mut Vec<usize>) {
    if !visited.insert(node.index()) {
        return;
    }
    order.push(node.index());
    for child in node.children() {
        dfs_order(&child, visited, order);
    }
}

// -- Animation resampling -------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interp {
    Step,
    Linear,
    Cubic,
}

fn interp_of(interp: Interpolation) -> Interp {
    match interp {
        Interpolation::Step => Interp::Step,
        Interpolation::Linear => Interp::Linear,
        Interpolation::CubicSpline => Interp::Cubic,
    }
}

struct RawVec3 {
    times: Vec<f32>,
    values: Vec<[f32; 3]>,
    interp: Interp,
}

struct RawQuat {
    times: Vec<f32>,
    values: Vec<[f32; 4]>,
    interp: Interp,
}

#[derive(Default)]
struct BoneAccum {
    translation: Option<RawVec3>,
    rotation: Option<RawQuat>,
    scale: Option<RawVec3>,
}

struct MorphAccum {
    node_idx: usize,
    times: Vec<f32>,
    weights: Vec<f32>,
    interp: Interp,
}

/// Reduce a bone's accumulated T/R/S channels to a single-interpolation track.
///
/// The IR carries one interpolation per bone track, so when every present
/// channel is STEP or every one is LINEAR the keyframes pass through natively.
/// Any CUBICSPLINE channel (or a STEP/LINEAR mix) is either kept as native
/// value keyframes (with tangents dropped) when `cubic_spline = "keyframes"`,
/// or resampled to a dense set of LINEAR keyframes at the sample rate.
fn finalize_bone_track(
    bone: u16,
    accum: BoneAccum,
    rate: f32,
    mode: CubicSplineMode,
) -> ModelBoneTrack {
    let mut interps = Vec::new();
    if let Some(c) = &accum.translation {
        interps.push(c.interp);
    }
    if let Some(c) = &accum.rotation {
        interps.push(c.interp);
    }
    if let Some(c) = &accum.scale {
        interps.push(c.interp);
    }
    let all_step = !interps.is_empty() && interps.iter().all(|i| *i == Interp::Step);
    let all_linear = !interps.is_empty() && interps.iter().all(|i| *i == Interp::Linear);

    if all_step || all_linear {
        let interpolation = if all_step {
            ModelInterpolation::Step
        } else {
            ModelInterpolation::Linear
        };
        return ModelBoneTrack {
            bone_index: bone,
            translations: accum
                .translation
                .as_ref()
                .map(native_vec3_keys)
                .unwrap_or_default(),
            rotations: accum
                .rotation
                .as_ref()
                .map(native_quat_keys)
                .unwrap_or_default(),
            scales: accum
                .scale
                .as_ref()
                .map(native_vec3_keys)
                .unwrap_or_default(),
            interpolation,
        };
    }

    let has_step = interps.contains(&Interp::Step);
    if mode == CubicSplineMode::Keyframes && !has_step {
        return ModelBoneTrack {
            bone_index: bone,
            translations: accum
                .translation
                .as_ref()
                .map(value_vec3_keys)
                .unwrap_or_default(),
            rotations: accum
                .rotation
                .as_ref()
                .map(value_quat_keys)
                .unwrap_or_default(),
            scales: accum
                .scale
                .as_ref()
                .map(value_vec3_keys)
                .unwrap_or_default(),
            interpolation: ModelInterpolation::Linear,
        };
    }

    // Resample every present channel onto a shared dense grid.
    let mut t0 = f32::INFINITY;
    let mut t1 = f32::NEG_INFINITY;
    for span in [
        accum.translation.as_ref().and_then(span_of),
        accum
            .rotation
            .as_ref()
            .map(|c| (c.times.first(), c.times.last()))
            .and_then(span_pair),
        accum.scale.as_ref().and_then(span_of),
    ]
    .into_iter()
    .flatten()
    {
        t0 = t0.min(span.0);
        t1 = t1.max(span.1);
    }
    if !t0.is_finite() || !t1.is_finite() {
        return ModelBoneTrack {
            bone_index: bone,
            translations: Vec::new(),
            rotations: Vec::new(),
            scales: Vec::new(),
            interpolation: ModelInterpolation::Linear,
        };
    }
    let grid = sample_grid(t0, t1, rate);
    ModelBoneTrack {
        bone_index: bone,
        translations: accum
            .translation
            .as_ref()
            .map(|c| {
                grid.iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_vec3(c, t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        rotations: accum
            .rotation
            .as_ref()
            .map(|c| {
                grid.iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_quat(c, t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        scales: accum
            .scale
            .as_ref()
            .map(|c| {
                grid.iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_vec3(c, t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        interpolation: ModelInterpolation::Linear,
    }
}

fn finalize_morph_tracks(
    accum: &MorphAccum,
    names: &[String],
    target_bone_index: u16,
    rate: f32,
    mode: CubicSplineMode,
    out: &mut Vec<ModelMorphTrack>,
) {
    let key_count = accum.times.len();
    if key_count == 0 {
        return;
    }
    let per_key = if accum.interp == Interp::Cubic {
        accum.weights.len() / (3 * key_count)
    } else {
        accum.weights.len() / key_count
    };
    if per_key == 0 {
        return;
    }

    for target in 0..per_key {
        let name = names
            .get(target)
            .cloned()
            .unwrap_or_else(|| format!("Morph{target}"));
        let (weights, interpolation) = match accum.interp {
            Interp::Step | Interp::Linear => {
                let keys = (0..key_count)
                    .map(|k| ModelKeyframe {
                        time: accum.times[k],
                        value: accum.weights[k * per_key + target],
                    })
                    .collect();
                let interp = if accum.interp == Interp::Step {
                    ModelInterpolation::Step
                } else {
                    ModelInterpolation::Linear
                };
                (keys, interp)
            }
            Interp::Cubic if mode == CubicSplineMode::Keyframes => {
                let keys = (0..key_count)
                    .map(|k| ModelKeyframe {
                        time: accum.times[k],
                        value: morph_value(&accum.weights, per_key, k, target),
                    })
                    .collect();
                (keys, ModelInterpolation::Linear)
            }
            Interp::Cubic => {
                let t0 = accum.times[0];
                let t1 = accum.times[key_count - 1];
                let grid = sample_grid(t0, t1, rate);
                let keys = grid
                    .iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_morph_cubic(&accum.times, &accum.weights, per_key, target, t),
                    })
                    .collect();
                (keys, ModelInterpolation::Linear)
            }
        };
        out.push(ModelMorphTrack {
            target_name: name,
            target_bone_index,
            weights,
            interpolation,
        });
    }
}

fn span_of(c: &RawVec3) -> Option<(f32, f32)> {
    span_pair((c.times.first(), c.times.last()))
}

fn span_pair(pair: (Option<&f32>, Option<&f32>)) -> Option<(f32, f32)> {
    match pair {
        (Some(&a), Some(&b)) => Some((a, b)),
        _ => None,
    }
}

fn sample_grid(t0: f32, t1: f32, rate: f32) -> Vec<f32> {
    if t1.partial_cmp(&t0) != Some(std::cmp::Ordering::Greater)
        || rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
    {
        return vec![t0];
    }
    let step = 1.0 / rate;
    let mut times = Vec::new();
    let mut t = t0;
    while t < t1 {
        times.push(t);
        t += step;
    }
    times.push(t1);
    times
}

fn native_vec3_keys(c: &RawVec3) -> Vec<ModelKeyframe<Vec3>> {
    c.times
        .iter()
        .zip(c.values.iter())
        .map(|(&time, &value)| ModelKeyframe {
            time,
            value: Vec3::from(value),
        })
        .collect()
}

fn native_quat_keys(c: &RawQuat) -> Vec<ModelKeyframe<Quat>> {
    c.times
        .iter()
        .zip(c.values.iter())
        .map(|(&time, &value)| ModelKeyframe {
            time,
            value: quat_norm(value),
        })
        .collect()
}

fn value_vec3_keys(c: &RawVec3) -> Vec<ModelKeyframe<Vec3>> {
    if c.interp != Interp::Cubic {
        return native_vec3_keys(c);
    }
    c.times
        .iter()
        .enumerate()
        .map(|(k, &time)| ModelKeyframe {
            time,
            value: Vec3::from(cubic_vec3(&c.values, k)),
        })
        .collect()
}

fn value_quat_keys(c: &RawQuat) -> Vec<ModelKeyframe<Quat>> {
    if c.interp != Interp::Cubic {
        return native_quat_keys(c);
    }
    c.times
        .iter()
        .enumerate()
        .map(|(k, &time)| ModelKeyframe {
            time,
            value: quat_norm(cubic_quat(&c.values, k)),
        })
        .collect()
}

fn segment(times: &[f32], t: f32) -> (usize, usize, f32) {
    let n = times.len();
    if n == 0 {
        return (0, 0, 0.0);
    }
    if t <= times[0] {
        return (0, 0, 0.0);
    }
    let last = n - 1;
    if t >= times[last] {
        return (last, last, 0.0);
    }
    let mut k0 = 0;
    for k in 0..last {
        if times[k] <= t && t < times[k + 1] {
            k0 = k;
            break;
        }
    }
    let dt = times[k0 + 1] - times[k0];
    let s = if dt > 0.0 { (t - times[k0]) / dt } else { 0.0 };
    (k0, k0 + 1, s)
}

fn eval_vec3(c: &RawVec3, t: f32) -> Vec3 {
    let (k0, k1, s) = segment(&c.times, t);
    match c.interp {
        Interp::Step => Vec3::from(c.values.get(k0).copied().unwrap_or([0.0; 3])),
        Interp::Linear => {
            let a = Vec3::from(c.values.get(k0).copied().unwrap_or([0.0; 3]));
            if k0 == k1 {
                return a;
            }
            let b = Vec3::from(c.values.get(k1).copied().unwrap_or([0.0; 3]));
            a.lerp(b, s)
        }
        Interp::Cubic => {
            let v0 = Vec3::from(cubic_vec3(&c.values, k0));
            if k0 == k1 {
                return v0;
            }
            let out0 = Vec3::from(cubic_out_vec3(&c.values, k0));
            let in1 = Vec3::from(cubic_in_vec3(&c.values, k1));
            let v1 = Vec3::from(cubic_vec3(&c.values, k1));
            let dt = c.times[k1] - c.times[k0];
            hermite_vec3(v0, out0, v1, in1, dt, s)
        }
    }
}

fn eval_quat(c: &RawQuat, t: f32) -> Quat {
    let (k0, k1, s) = segment(&c.times, t);
    match c.interp {
        Interp::Step => quat_norm(c.values.get(k0).copied().unwrap_or([0.0, 0.0, 0.0, 1.0])),
        Interp::Linear => {
            let a = quat_norm(c.values.get(k0).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]));
            if k0 == k1 {
                return a;
            }
            let b = quat_norm(c.values.get(k1).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]));
            a.slerp(b, s)
        }
        Interp::Cubic => {
            let v0 = quat_norm(cubic_quat(&c.values, k0));
            if k0 == k1 {
                return v0;
            }
            let out0 = quat_raw(cubic_out_quat(&c.values, k0));
            let in1 = quat_raw(cubic_in_quat(&c.values, k1));
            let v1 = quat_norm(cubic_quat(&c.values, k1));
            let dt = c.times[k1] - c.times[k0];
            hermite_quat(v0, out0, v1, in1, dt, s)
        }
    }
}

fn eval_morph_cubic(times: &[f32], weights: &[f32], per_key: usize, target: usize, t: f32) -> f32 {
    let (k0, k1, s) = segment(times, t);
    let v0 = morph_value(weights, per_key, k0, target);
    if k0 == k1 {
        return v0;
    }
    let out0 = morph_out(weights, per_key, k0, target);
    let in1 = morph_in(weights, per_key, k1, target);
    let v1 = morph_value(weights, per_key, k1, target);
    let dt = times[k1] - times[k0];
    let (h00, h10, h01, h11) = hermite_basis(s);
    v0 * h00 + out0 * (h10 * dt) + v1 * h01 + in1 * (h11 * dt)
}

fn hermite_basis(s: f32) -> (f32, f32, f32, f32) {
    let s2 = s * s;
    let s3 = s2 * s;
    (
        2.0 * s3 - 3.0 * s2 + 1.0,
        s3 - 2.0 * s2 + s,
        -2.0 * s3 + 3.0 * s2,
        s3 - s2,
    )
}

fn hermite_vec3(v0: Vec3, out0: Vec3, v1: Vec3, in1: Vec3, dt: f32, s: f32) -> Vec3 {
    let (h00, h10, h01, h11) = hermite_basis(s);
    v0 * h00 + out0 * (h10 * dt) + v1 * h01 + in1 * (h11 * dt)
}

fn hermite_quat(v0: Quat, out0: Quat, v1: Quat, in1: Quat, dt: f32, s: f32) -> Quat {
    let (h00, h10, h01, h11) = hermite_basis(s);
    let r = quat_vec4(v0) * h00
        + quat_vec4(out0) * (h10 * dt)
        + quat_vec4(v1) * h01
        + quat_vec4(in1) * (h11 * dt);
    Quat::from_vec4(r).normalize()
}

fn quat_vec4(q: Quat) -> Vec4 {
    Vec4::new(q.x, q.y, q.z, q.w)
}

fn cubic_vec3(values: &[[f32; 3]], k: usize) -> [f32; 3] {
    values.get(3 * k + 1).copied().unwrap_or([0.0; 3])
}
fn cubic_out_vec3(values: &[[f32; 3]], k: usize) -> [f32; 3] {
    values.get(3 * k + 2).copied().unwrap_or([0.0; 3])
}
fn cubic_in_vec3(values: &[[f32; 3]], k: usize) -> [f32; 3] {
    values.get(3 * k).copied().unwrap_or([0.0; 3])
}
fn cubic_quat(values: &[[f32; 4]], k: usize) -> [f32; 4] {
    values
        .get(3 * k + 1)
        .copied()
        .unwrap_or([0.0, 0.0, 0.0, 1.0])
}
fn cubic_out_quat(values: &[[f32; 4]], k: usize) -> [f32; 4] {
    values
        .get(3 * k + 2)
        .copied()
        .unwrap_or([0.0, 0.0, 0.0, 0.0])
}
fn cubic_in_quat(values: &[[f32; 4]], k: usize) -> [f32; 4] {
    values.get(3 * k).copied().unwrap_or([0.0, 0.0, 0.0, 0.0])
}

fn morph_value(weights: &[f32], per_key: usize, k: usize, target: usize) -> f32 {
    weights
        .get((3 * k + 1) * per_key + target)
        .copied()
        .unwrap_or(0.0)
}
fn morph_out(weights: &[f32], per_key: usize, k: usize, target: usize) -> f32 {
    weights
        .get((3 * k + 2) * per_key + target)
        .copied()
        .unwrap_or(0.0)
}
fn morph_in(weights: &[f32], per_key: usize, k: usize, target: usize) -> f32 {
    weights
        .get((3 * k) * per_key + target)
        .copied()
        .unwrap_or(0.0)
}

fn quat_norm(v: [f32; 4]) -> Quat {
    let q = Quat::from_array(v);
    if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn quat_raw(v: [f32; 4]) -> Quat {
    Quat::from_array(v)
}

// -- Raw-JSON PBR extensions ---------------------------------------------
