use super::console_level_rank;

#[test]
fn console_level_rank_accepts_only_canonical_levels() {
    assert_eq!(console_level_rank("Info"), Some(1));
    assert_eq!(console_level_rank("Warn"), Some(2));
    assert_eq!(console_level_rank("Error"), Some(3));
    assert_eq!(console_level_rank("Unknown"), None);
}

#[test]
fn a_job_fails_with_the_kind_its_route_would_have_answered() {
    use super::job_error_kind;
    use crate::session::EditorCommandErrorKind as Job;
    use acacia_editor_protocol::EditorHostErrorKind as Route;

    for (route, job) in [
        (Route::Project, Job::Project),
        (Route::State, Job::State),
        (Route::Asset, Job::Asset),
        (Route::Validation, Job::Validation),
        (Route::InvalidArguments, Job::Validation),
        (Route::ExternalTool, Job::ExternalTool),
        (Route::IO, Job::IO),
        (Route::HostFailure, Job::Unknown),
        (Route::MissingRoute, Job::Unknown),
    ] {
        assert_eq!(job_error_kind(&route), job, "{route:?}");
    }
}
