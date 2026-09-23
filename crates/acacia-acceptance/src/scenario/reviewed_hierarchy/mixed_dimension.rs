use super::{
    contract::{
        finish, qualify_callback_identity, require_equal, CallbackCommandProjection,
        CallbackDropZone, CallbackErrorKind, CallbackRefreshHint, CallbackStatus,
        HierarchyCallbackObservation, HierarchyUiOracleError, UiDiagnosticProjection,
    },
    expected::{initial_rows, selected_sprite_state},
    fixture::{SPRITE_ID, WORLD_ROOT_ID},
};

#[cfg(test)]
const DIMENSION_RULE: &str = "a 2D or 3D node needs a same-dimension parent, \
                               and a general parent accepts only general children";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct QualifiedMixedDimensionRejection {
    pub command: CallbackCommandProjection,
    pub reviewed_diagnostics: Vec<UiDiagnosticProjection>,
}

pub(super) fn qualify_mixed_dimension_drop(
    observation: &HierarchyCallbackObservation,
) -> Result<QualifiedMixedDimensionRejection, HierarchyUiOracleError> {
    let expected_state = selected_sprite_state();
    let expected_rows = initial_rows(Some(SPRITE_ID));
    let mut violations = Vec::new();
    qualify_callback_identity(
        &mut violations,
        observation,
        SPRITE_ID,
        WORLD_ROOT_ID,
        CallbackDropZone::Inside,
    );
    require_equal(
        &mut violations,
        "pre-drop editor state",
        &observation.before,
        &expected_state,
    );
    require_equal(
        &mut violations,
        "pre-drop authored hierarchy rows",
        &observation.rows_before,
        &expected_rows,
    );
    qualify_failed_command(&mut violations, &observation.command);
    require_equal(
        &mut violations,
        "world after rejected drop",
        &observation.after.world,
        &observation.before.world,
    );
    require_equal(
        &mut violations,
        "selection after rejected drop",
        &observation.after.selection,
        &observation.before.selection,
    );
    require_equal(
        &mut violations,
        "history after rejected drop",
        &observation.after.history,
        &observation.before.history,
    );
    require_equal(
        &mut violations,
        "reviewed world after rejected drop",
        &observation.after.world,
        &expected_state.world,
    );
    require_equal(
        &mut violations,
        "reviewed selection after rejected drop",
        &observation.after.selection,
        &expected_state.selection,
    );
    require_equal(
        &mut violations,
        "reviewed history after rejected drop",
        &observation.after.history,
        &expected_state.history,
    );
    require_equal(
        &mut violations,
        "authored hierarchy after rejected drop",
        &observation.rows_after,
        &observation.rows_before,
    );
    require_equal(
        &mut violations,
        "reviewed authored hierarchy after rejected drop",
        &observation.rows_after,
        &expected_rows,
    );
    qualify_diagnostics(&mut violations, &observation.appended_diagnostics);
    finish(violations)?;
    Ok(QualifiedMixedDimensionRejection {
        command: observation.command.clone(),
        reviewed_diagnostics: observation.appended_diagnostics.clone(),
    })
}

#[cfg(test)]
#[must_use]
fn reviewed_command() -> CallbackCommandProjection {
    CallbackCommandProjection {
        status: CallbackStatus::Failed,
        message: mixed_dimension_error(),
        source: "world nodes".to_owned(),
        error_kind: Some(CallbackErrorKind::Validation),
        refresh_hints: vec![CallbackRefreshHint::Console],
        has_history_replay: false,
    }
}

#[cfg(test)]
#[must_use]
fn reviewed_diagnostics() -> Vec<UiDiagnosticProjection> {
    let error = mixed_dimension_error();
    let warning = format!(
        "Cannot reparent 2D node 'Sprite' under 3D node '{WORLD_ROOT_ID}': {DIMENSION_RULE}."
    );
    vec![
        UiDiagnosticProjection {
            level: "Warn".to_owned(),
            summary: warning.clone(),
            detail: warning,
            source: "world nodes".to_owned(),
        },
        UiDiagnosticProjection {
            level: "Error".to_owned(),
            summary: error.clone(),
            detail: error,
            source: "world nodes".to_owned(),
        },
    ]
}

fn qualify_failed_command(violations: &mut Vec<String>, command: &CallbackCommandProjection) {
    require_equal(
        violations,
        "typed failed command status",
        &command.status,
        &CallbackStatus::Failed,
    );
    require_equal(
        violations,
        "typed failed command error kind",
        &command.error_kind,
        &Some(CallbackErrorKind::Validation),
    );
    require_equal(
        violations,
        "failed command source",
        &command.source,
        &"world nodes".to_owned(),
    );
    require_equal(
        violations,
        "failed command refresh boundary",
        &command.refresh_hints,
        &vec![CallbackRefreshHint::Console],
    );
    require_equal(
        violations,
        "failed command history replay",
        &command.has_history_replay,
        &false,
    );
    require_semantic_dimension_text(
        violations,
        "failed command message",
        &command.message,
        SPRITE_ID,
    );
}

fn qualify_diagnostics(violations: &mut Vec<String>, diagnostics: &[UiDiagnosticProjection]) {
    require_equal(
        violations,
        "appended UI diagnostic count",
        &diagnostics.len(),
        &2,
    );
    let Some(warning) = diagnostics.first() else {
        return;
    };
    let Some(error) = diagnostics.get(1) else {
        return;
    };
    require_equal(
        violations,
        "warning diagnostic level",
        &warning.level,
        &"Warn".to_owned(),
    );
    require_equal(
        violations,
        "error diagnostic level",
        &error.level,
        &"Error".to_owned(),
    );
    for (label, diagnostic, source_identity) in
        [("warning", warning, "Sprite"), ("error", error, SPRITE_ID)]
    {
        require_equal(
            violations,
            &format!("{label} diagnostic source"),
            &diagnostic.source,
            &"world nodes".to_owned(),
        );
        require_equal(
            violations,
            &format!("{label} diagnostic summary and detail"),
            &diagnostic.summary,
            &diagnostic.detail,
        );
        require_semantic_dimension_text(
            violations,
            &format!("{label} diagnostic"),
            &diagnostic.detail,
            source_identity,
        );
    }
}

fn require_semantic_dimension_text(
    violations: &mut Vec<String>,
    label: &str,
    text: &str,
    source_identity: &str,
) {
    for required in [source_identity, WORLD_ROOT_ID, "2D", "3D"] {
        if !text.contains(required) {
            violations.push(format!("{label} does not identify `{required}`"));
        }
    }
}

#[cfg(test)]
fn mixed_dimension_error() -> String {
    format!(
        "Move failed: cannot reparent {SPRITE_ID} (2D) under \
         {WORLD_ROOT_ID} (3D): {DIMENSION_RULE}"
    )
}

#[cfg(test)]
#[path = "../../tests/scenario/reviewed_hierarchy/mixed_dimension/mod.rs"]
mod tests;
