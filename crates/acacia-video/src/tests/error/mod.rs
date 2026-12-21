use super::*;

#[test]
fn category_codes_are_distinct_and_never_zero() {
    let categories = [
        VideoErrorCategory::Source,
        VideoErrorCategory::Unsupported,
        VideoErrorCategory::Decode,
        VideoErrorCategory::Empty,
        VideoErrorCategory::Presentation,
    ];
    let mut codes: Vec<u8> = categories.iter().map(|c| c.code_internal()).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), categories.len(), "codes collide");
    assert!(!codes.contains(&0), "zero must not read as a real category");
}

#[test]
fn only_a_missing_source_and_a_refused_frame_are_worth_retrying() {
    assert!(VideoErrorCategory::Source.is_retryable());
    // The asker differs from the source case -- the next frame's upload is what
    // tries again -- but the answer to "could this come back?" is the same yes.
    assert!(VideoErrorCategory::Presentation.is_retryable());
    assert!(!VideoErrorCategory::Unsupported.is_retryable());
    assert!(!VideoErrorCategory::Decode.is_retryable());
    assert!(!VideoErrorCategory::Empty.is_retryable());
}

/// The frame decoded. Naming a backend would point at the half that worked.
#[test]
fn a_presentation_failure_names_no_backend() {
    let error = VideoPlaybackError::presentation("the GPU refused a video frame: out of memory");
    assert_eq!(error.category(), VideoErrorCategory::Presentation);
    assert_eq!(error.backend_internal(), None);
    assert!(error.is_retryable());
    assert!(error.message().contains("out of memory"));
}

#[test]
fn a_decode_error_keeps_its_category_and_text() {
    let error = VideoPlaybackError::decode_internal(&VideoError::Decode("bad packet".into()), None);
    assert_eq!(error.category(), VideoErrorCategory::Decode);
    assert!(error.message().contains("bad packet"));
    assert!(!error.is_retryable());
    assert_eq!(error.backend_internal(), None);
}

#[test]
fn an_unsupported_error_is_not_a_decode_error() {
    let error = VideoPlaybackError::decode_internal(&VideoError::Unsupported("av2".into()), None);
    assert_eq!(error.category(), VideoErrorCategory::Unsupported);
}

#[test]
fn an_empty_clip_reports_its_own_category() {
    let error = VideoPlaybackError::decode_internal(&VideoError::Empty, None);
    assert_eq!(error.category(), VideoErrorCategory::Empty);
}

#[test]
fn a_load_failure_is_a_retryable_source_error_with_no_backend() {
    let error = VideoPlaybackError::source("clip.webm not found");
    assert_eq!(error.category(), VideoErrorCategory::Source);
    assert!(error.is_retryable());
    assert_eq!(error.backend_internal(), None);
    assert_eq!(error.to_string(), "clip.webm not found");
}

#[test]
fn the_chosen_backend_is_named_in_the_text() {
    let error =
        VideoPlaybackError::decode_internal(&VideoError::Decode("bad packet".into()), Some(BackendId::Av1Software));
    assert_eq!(error.backend_internal(), Some(BackendId::Av1Software));
    assert!(error.to_string().ends_with("[av1-software]"));
}
