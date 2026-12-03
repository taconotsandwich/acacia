use std::path::Path;

use super::{AgenticJobStatus, session_record_path, sessions_dir};

#[test]
fn a_session_records_its_registration_inside_the_project() {
    let project = Path::new("game");
    let sessions = project.join(".acacia").join("editor").join("sessions");
    assert_eq!(sessions_dir(project), sessions);
    assert_eq!(session_record_path(project, "agent-1"), sessions.join("agent-1.json"));
}

#[test]
fn only_a_job_that_can_no_longer_change_is_terminal() {
    for status in [AgenticJobStatus::Queued, AgenticJobStatus::Running] {
        assert!(!status.is_terminal(), "{status:?}");
    }
    for status in [
        AgenticJobStatus::Succeeded,
        AgenticJobStatus::Failed,
        AgenticJobStatus::Cancelled,
        AgenticJobStatus::Abandoned,
        AgenticJobStatus::Interrupted,
    ] {
        assert!(status.is_terminal(), "{status:?}");
    }
}
