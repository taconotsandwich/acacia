// common/view_uniform.wgsl - Single-matrix view-projection uniform shared across 2D, line, and immediate passes

struct ViewUniform {
    view_projection: mat4x4<f32>,
};
