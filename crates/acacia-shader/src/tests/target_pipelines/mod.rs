use super::*;

fn not_ready() -> ShaderError {
    GpuError::PipelineNotReady.into()
}

fn invalid(message: &str) -> ShaderError {
    GpuError::ShaderCompilation(message.into()).into()
}

fn unexpected(error: &ShaderError) {
    panic!("a pending pipeline is not an error: {error}");
}

#[test]
fn a_pending_target_is_asked_for_again_until_it_is_ready() {
    let mut pipelines = TargetPipelines::<u8, u32>::default();
    let mut builds = 0;
    for _ in 0..2 {
        let pending = pipelines.get_or_build(
            1,
            || {
                builds += 1;
                Err(not_ready())
            },
            unexpected,
        );
        assert_eq!(pending, None);
        assert_eq!(pipelines.get(&1), None);
    }
    assert_eq!(builds, 2);

    assert_eq!(
        pipelines.get_or_build(1, || Ok::<_, ShaderError>(7), unexpected),
        Some(7)
    );
    assert_eq!(pipelines.get(&1), Some(&7));
    let ready = pipelines.get_or_build(1, || -> Result<u32, ShaderError> { panic!("built twice") }, unexpected);
    assert_eq!(ready, Some(7));
}

#[test]
fn a_failed_target_reports_its_error_once_and_is_not_built_again() {
    let mut pipelines = TargetPipelines::<u8, u32>::default();
    let mut reported = Vec::new();
    assert_eq!(pipelines.get_or_build(1, || Err(not_ready()), unexpected), None);
    let failed = pipelines.get_or_build(
        1,
        || Err(GpuError::ShaderCompilation("bad sample count".into())),
        |error| reported.push(error.to_string()),
    );
    assert_eq!(failed, None);
    assert_eq!(reported, ["shader compilation failed: bad sample count"]);

    let repeated = pipelines.get_or_build(
        1,
        || -> Result<u32, ShaderError> { panic!("built after it failed") },
        unexpected,
    );
    assert_eq!(repeated, None);
    assert_eq!(pipelines.get(&1), None);
}

#[test]
fn targets_do_not_share_their_state() {
    let mut pipelines = TargetPipelines::<u8, u32>::default();
    assert_eq!(pipelines.get_or_build(1, || Err(invalid("one")), |_| {}), None);
    assert_eq!(
        pipelines.get_or_build(2, || Ok::<_, ShaderError>(2), unexpected),
        Some(2)
    );
    assert_eq!(pipelines.get(&1), None);
    assert_eq!(pipelines.get(&2), Some(&2));
}

#[test]
fn a_batch_is_done_only_when_every_pipeline_is_ready() {
    let mut ready = PipelineBatch::default();
    assert_eq!(ready.take(Ok::<_, ShaderError>(1)), Some(1));
    assert_eq!(ready.take(Ok::<_, GpuError>(2)), Some(2));
    assert!(ready.finish().is_ok());

    let mut pending = PipelineBatch::default();
    assert_eq!(pending.take(Err::<u32, _>(not_ready())), None);
    assert_eq!(pending.take(Ok::<_, ShaderError>(2)), Some(2));
    assert!(pending.finish().is_err_and(|error| error.is_pipeline_not_ready()));
}

#[test]
fn a_batch_reports_its_first_real_error_over_a_pending_pipeline() {
    for results in [
        [not_ready(), invalid("first"), invalid("second")],
        [invalid("first"), not_ready(), invalid("second")],
        [invalid("first"), invalid("second"), not_ready()],
    ] {
        let mut batch = PipelineBatch::default();
        for error in results {
            assert_eq!(batch.take(Err::<u32, _>(error)), None);
        }
        assert_eq!(
            batch.finish().unwrap_err().to_string(),
            "shader compilation failed: first"
        );
    }
}
