struct ViewUniform {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = view.view_projection * vec4<f32>(input.position, 1.0);
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}

struct ReactiveOutput {
    @location(0) color: vec4<f32>,
    // What the primitive covers, blended as its colour is, in the red of
    // the output's reactive target.
    @location(1) reactive: vec4<f32>,
};

// fs_main in a jittered view, which also marks the primitive's pixels for
// the resolve to take from this frame.
@fragment
fn fs_reactive(input: VertexOutput) -> ReactiveOutput {
    var output: ReactiveOutput;
    output.color = input.color;
    output.reactive = vec4<f32>(1.0, 1.0, 1.0, input.color.a);
    return output;
}
