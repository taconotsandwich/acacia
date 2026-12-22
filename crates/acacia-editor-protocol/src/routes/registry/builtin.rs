//! The tools every session has whatever its project loads. The host answers
//! them itself, so they carry no route spec.

route_ids! {
    EDITOR_SESSION_JOBS_CANCEL => "Acacia.Editor.Session.Jobs.Cancel";
    PROJECT_JOBS_READ_ARTIFACT => "Acacia.Project.Jobs.ReadArtifact";
    EDITOR_SESSION_STATUS => "Acacia.Editor.Session.Status";
}
