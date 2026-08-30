/// A deduplication key for one output vertex. Positions/normals/UVs/colors are
/// compared by exact bit pattern, and control point keeps split vertices that
/// merge otherwise-identical corners from separate control points distinct so
/// skin and morph expansion stays correct.
#[derive(PartialEq, Eq, Hash)]
struct VertexKey {
    control_point: u32,
    position: [u32; 3],
    normal: [u32; 3],
    uvs: Vec<[u32; 2]>,
    color: Option<[u32; 4]>,
}

impl VertexKey {
    fn new(
        control_point: u32,
        position: [f32; 3],
        normal: [f32; 3],
        uvs: &[[f32; 2]],
        has_color: bool,
        color: [f32; 4],
    ) -> Self {
        Self {
            control_point,
            position: position.map(f32::to_bits),
            normal: normal.map(f32::to_bits),
            uvs: uvs.iter().map(|uv| uv.map(f32::to_bits)).collect(),
            color: if has_color {
                Some(color.map(f32::to_bits))
            } else {
                None
            },
        }
    }
}

fn build_morph(
    channel: &BlendChannel,
    shape: &BlendShape,
    control_points: &[u32],
) -> Option<ModelMorph> {
    let count = shape
        .offset_vertices
        .len()
        .min(shape.position_offsets.len());
    let mut position_by_cp: HashMap<u32, [f32; 3]> = HashMap::new();
    for i in 0..count {
        let cp = shape.offset_vertices[i];
        let d = shape.position_offsets[i];
        position_by_cp.insert(cp, [d.x as f32, d.y as f32, d.z as f32]);
    }
    let has_normals = shape.normal_offsets.len() == shape.offset_vertices.len()
        && !shape.normal_offsets.is_empty();
    let mut normal_by_cp: HashMap<u32, [f32; 3]> = HashMap::new();
    if has_normals {
        for i in 0..count {
            let cp = shape.offset_vertices[i];
            let d = shape.normal_offsets[i];
            normal_by_cp.insert(cp, [d.x as f32, d.y as f32, d.z as f32]);
        }
    }

    let mut position_deltas = Vec::with_capacity(control_points.len());
    let mut normal_deltas = Vec::with_capacity(control_points.len());
    let mut any = false;
    for &cp in control_points {
        let position = position_by_cp.get(&cp).copied().unwrap_or([0.0, 0.0, 0.0]);
        let normal = normal_by_cp.get(&cp).copied().unwrap_or([0.0, 0.0, 0.0]);
        if position != [0.0, 0.0, 0.0] || normal != [0.0, 0.0, 0.0] {
            any = true;
        }
        position_deltas.push(position);
        normal_deltas.push(normal);
    }
    if !any {
        return None;
    }
    Some(ModelMorph {
        name: blend_channel_name(channel),
        default_weight: channel.weight as f32,
        position_deltas,
        normal_deltas,
    })
}

fn light_to_model(light: &Light) -> ModelLight {
    let color = [
        light.color.x as f32,
        light.color.y as f32,
        light.color.z as f32,
    ];
    match light.type_ {
        ufbx::LightType::Directional => ModelLight::Directional {
            color,
            intensity: light.intensity as f32,
        },
        ufbx::LightType::Spot => {
            let outer_deg = (light.outer_angle as f32).clamp(0.1, 179.0);
            let inner_deg = (light.inner_angle as f32).clamp(0.0, outer_deg);
            ModelLight::Spot {
                color,
                intensity: light.intensity as f32 * 800.0,
                range: 20.0,
                inner_angle: inner_deg.to_radians(),
                outer_angle: outer_deg.to_radians(),
            }
        }
        _ => ModelLight::Point {
            color,
            intensity: light.intensity as f32 * 800.0,
            range: 20.0,
        },
    }
}

fn camera_to_model(camera: &Camera) -> ModelCamera {
    let projection = match camera.projection_mode {
        ufbx::ProjectionMode::Orthographic => CameraProjection::Orthographic,
        ufbx::ProjectionMode::Perspective => CameraProjection::Perspective,
    };
    let (aspect, orthographic_size) = resolve_camera_frame(
        projection,
        camera.aspect_ratio,
        camera.orthographic_size.x,
        camera.orthographic_size.y,
        camera.orthographic_extent,
    );
    let fov_deg = if camera.field_of_view_deg.y > 0.0 {
        camera.field_of_view_deg.y
    } else {
        camera.field_of_view_deg.x
    };
    let fov = if fov_deg.is_finite() && fov_deg > 0.0 {
        (fov_deg as f32).clamp(1.0, 179.0)
    } else {
        60.0
    };
    let near = if camera.near_plane.is_finite() && camera.near_plane > 0.0 {
        (camera.near_plane as f32).max(0.001)
    } else {
        0.1
    };
    let far = if camera.far_plane.is_finite() && (camera.far_plane as f32) > near {
        (camera.far_plane as f32).max(near + 0.001)
    } else {
        1000.0_f32.max(near + 0.001)
    };
    ModelCamera {
        projection,
        fov,
        aspect,
        orthographic_size,
        near,
        far,
    }
}

fn resolve_camera_frame(
    projection: CameraProjection,
    aspect_ratio: f64,
    orthographic_width: f64,
    orthographic_height: f64,
    orthographic_extent: f64,
) -> (f32, f32) {
    if projection == CameraProjection::Perspective {
        let aspect = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
            aspect_ratio as f32
        } else {
            16.0 / 9.0
        };
        return (aspect, 20.0);
    }

    let fallback_size = if orthographic_extent.is_finite() && orthographic_extent > 0.0 {
        orthographic_extent as f32
    } else {
        20.0
    };
    let width = if orthographic_width.is_finite() && orthographic_width > 0.0 {
        orthographic_width as f32
    } else {
        fallback_size
    };
    let height = if orthographic_height.is_finite() && orthographic_height > 0.0 {
        orthographic_height as f32
    } else {
        fallback_size
    };
    (width / height, height)
}

fn effective_color_space(
    settings: &ResolvedModelImportSettings,
    default: ColorSpace,
) -> ColorSpace {
    match settings.texture_color_space {
        TextureColorSpacePolicy::Auto => default,
        TextureColorSpacePolicy::Srgb => ColorSpace::Srgb,
        TextureColorSpacePolicy::Linear => ColorSpace::Linear,
    }
}

fn nearest_bone_parent(node: &Node, is_bone: &HashSet<u32>, bone_index: &HashMap<u32, u16>) -> i16 {
    let mut current = node.parent.as_ref();
    while let Some(parent) = current {
        let pid = parent.element.element_id;
        if is_bone.contains(&pid) {
            return bone_index
                .get(&pid)
                .copied()
                .map(|v| v as i16)
                .unwrap_or(-1);
        }
        current = parent.parent.as_ref();
    }
    -1
}

fn matrix_to_mat4(m: ufbx::Matrix) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(m.m00 as f32, m.m10 as f32, m.m20 as f32, 0.0),
        Vec4::new(m.m01 as f32, m.m11 as f32, m.m21 as f32, 0.0),
        Vec4::new(m.m02 as f32, m.m12 as f32, m.m22 as f32, 0.0),
        Vec4::new(m.m03 as f32, m.m13 as f32, m.m23 as f32, 1.0),
    )
}

fn transform_to_model(t: ufbx::Transform) -> ModelTransform {
    ModelTransform {
        position: [
            t.translation.x as f32,
            t.translation.y as f32,
            t.translation.z as f32,
        ],
        rotation: [
            t.rotation.x as f32,
            t.rotation.y as f32,
            t.rotation.z as f32,
            t.rotation.w as f32,
        ],
        scale: [t.scale.x as f32, t.scale.y as f32, t.scale.z as f32],
    }
}

fn transform_to_bone(t: ufbx::Transform) -> ModelBoneTransform {
    ModelBoneTransform {
        translation: vec3f(t.translation),
        rotation: quatf(t.rotation),
        scale: vec3f(t.scale),
    }
}

fn vec3f(v: ufbx::Vec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

fn quatf(q: ufbx::Quat) -> Quat {
    Quat::from_xyzw(q.x as f32, q.y as f32, q.z as f32, q.w as f32)
}
