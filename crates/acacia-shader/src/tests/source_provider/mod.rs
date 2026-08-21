use super::*;

#[test]
fn provider_read_success() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/main.wgsl", "fn main() {}");

    let result = provider
        .read("shaders/main.wgsl")
        .expect("should find source");
    assert_eq!(result, "fn main() {}");
}

#[test]
fn provider_read_not_found() {
    let provider = InMemorySourceProvider::new();

    let err = provider
        .read("shaders/missing.wgsl")
        .expect_err("should not find source");
    match err {
        ShaderError::ImportNotFound { path } => {
            assert_eq!(path, "shaders/missing.wgsl");
        }
        other => panic!("expected ImportNotFound, got: {other}"),
    }
}

#[test]
fn provider_exact_content() {
    let source = r#"// Vertex shader
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 3.0, -1.0),
    vec2<f32>(-1.0,  3.0),
);
let pos = positions[idx];
return vec4<f32>(pos, 0.0, 1.0);
}
"#;

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/fullscreen.wgsl", source);

    let result = provider
        .read("shaders/fullscreen.wgsl")
        .expect("should find source");
    assert_eq!(result, source);
}
