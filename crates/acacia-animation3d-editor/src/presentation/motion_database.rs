use crate::motion_database_authoring::{
    MotionDatabaseCandidate, MotionDatabaseEditorSnapshot, MotionDatabasePreviewSnapshot, MotionDatabaseQuery,
    MotionDatabaseSubject,
};
use acacia_editor::state::EditorDiagnostic;

pub fn stamp(view: &MotionDatabaseEditorSnapshot) -> String {
    format!("{}:{}:{}", view.asset_id, view.source_sha256, view.revision)
}

/// The draft as a whole. Each problem is shown on the row it belongs to.
pub fn status(view: &MotionDatabaseEditorSnapshot, project: &[EditorDiagnostic]) -> String {
    let asset = view.asset_id.to_string();
    if let Some(failure) = project
        .iter()
        .find(|diagnostic| diagnostic.asset_id() == Some(asset.as_str()))
    {
        return format!(
            "The last import stopped at this database and changed nothing: {}",
            failure.message
        );
    }
    let text = match (view.diagnostics.is_empty(), view.dirty) {
        (false, _) => "This draft cannot bake. Its problems are shown where they belong.",
        (true, true) => "Valid draft. Apply saves one undoable asset edit and bakes it.",
        (true, false) => "The database bakes as authored.",
    };
    text.to_owned()
}

/// What the draft's problems say about one part of it, empty when nothing does.
pub fn issue(view: &MotionDatabaseEditorSnapshot, subject: MotionDatabaseSubject) -> String {
    view.diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.subject == subject)
        .map(|diagnostic| diagnostic.message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn preview_status(preview: &MotionDatabasePreviewSnapshot) -> String {
    match &preview.pose {
        Ok(_) => format!(
            "{:.3} / {:.3} s. {} frames of {} features. Rest pose: blue. Result: orange.",
            preview.time, preview.duration, preview.frame_count, preview.dimension
        ),
        Err(error) => error.clone(),
    }
}

/// The latest search, whose first candidate is its result.
pub fn query_status(query: &MotionDatabaseQuery) -> String {
    format!(
        "Searched {:.3} s ago, ranking {} candidates. The result was {}.",
        query.seconds_since_query,
        query.candidates.len(),
        if query.accepted {
            "accepted"
        } else {
            "not enough better to switch to"
        }
    )
}

/// A ranked frame and what its cost is made of. `clip` names the frame's clip.
pub fn candidate_label(candidate: &MotionDatabaseCandidate, clip: &str) -> String {
    let [positions, velocities, trajectory, facings] = candidate.group_costs;
    format!(
        "Frame {}: {clip} at {:.3} s. Cost {:.3}: pose {positions:.3}, velocity {velocities:.3}, trajectory {trajectory:.3}, facing {facings:.3}.",
        candidate.frame, candidate.time, candidate.cost
    )
}
