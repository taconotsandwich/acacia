use super::*;

#[test]
fn resource_not_found_display() {
    let err = RenderGraphError::ResourceNotFound("albedo".into());
    assert_eq!(format!("{err}"), "resource not found: \"albedo\"");
}

#[test]
fn resource_not_written_display() {
    let err = RenderGraphError::ResourceNotWritten("depth".into());
    assert_eq!(format!("{err}"), "resource \"depth\" has no writer pass");
}

#[test]
fn orphan_writer_display() {
    let err = RenderGraphError::OrphanWriter {
        pass: "ssao_blur".into(),
        resource: "ao_blurred".into(),
    };
    assert_eq!(
        format!("{err}"),
        "pass \"ssao_blur\" writes resource \"ao_blurred\" but no pass reads it"
    );
}

#[test]
fn cyclic_dependency_display() {
    let err = RenderGraphError::CyclicDependency;
    assert_eq!(format!("{err}"), "render graph contains a cycle");
}

#[test]
fn no_output_display() {
    let err = RenderGraphError::NoOutput;
    assert!(format!("{err}").contains("no output"));
}

#[test]
fn duplicate_resource_display() {
    let err = RenderGraphError::DuplicateResource("hdr".into());
    assert_eq!(format!("{err}"), "duplicate resource: \"hdr\"");
}

#[test]
fn gpu_error_wrapping() {
    let gpu_err = acacia_gpu::GpuError::NoAdapter(Default::default());
    let err = crate::engine::render_graph_error_from_gpu(gpu_err);
    assert!(format!("{err}").contains("gpu error"));
}
