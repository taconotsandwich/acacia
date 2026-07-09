//! Build-time validator for `timeline.toml`. Runs during bindgen and surfaces structural
//! mistakes (duplicate track names, missing required fields, well-known type mismatches)
//! before any C# is emitted.
//!
//! Spec: the design notes section 7. The runtime validator in
//! `dotnet/Acacia/Engine/Timeline/TimelineValidator.cs` handles asset-level invariants
//! (three-way clip overlap, marker-past-duration, etc.); this module handles
//! schema-definition-level invariants that are only checkable at build time when the full
//! track-type table is in hand.

use crate::timeline_loader::TimelineApi;

/// Severity of a [`TimelineApiDiagnostic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Spec violation that should fail the build.
    Error,
    /// Authoring smell that does not block the build but suggests a fix.
    Warning,
}

/// One validator finding.
#[derive(Debug, Clone)]
pub struct TimelineApiDiagnostic {
    pub severity: Severity,
    pub message: String,
    /// Index into `TimelineApi.track_types`, or `None` when the diagnostic is schema-wide.
    pub track_index: Option<usize>,
}

impl TimelineApiDiagnostic {
    fn error(message: impl Into<String>, track_index: Option<usize>) -> Self {
        Self {
            severity: Severity::Error,
            message: message.into(),
            track_index,
        }
    }

    fn warning(message: impl Into<String>, track_index: Option<usize>) -> Self {
        Self {
            severity: Severity::Warning,
            message: message.into(),
            track_index,
        }
    }
}

/// Run every check against `api`. Returns diagnostics in stable order so callers can rely on
/// the output for deterministic build logs.
pub fn validate(api: &TimelineApi) -> Vec<TimelineApiDiagnostic> {
    let mut diagnostics = Vec::new();
    check_unique_names(api, &mut diagnostics);
    check_unique_binders(api, &mut diagnostics);
    check_required_fields(api, &mut diagnostics);
    check_known_property_types(api, &mut diagnostics);
    check_supported_codegen_templates(api, &mut diagnostics);
    diagnostics
}

/// Convenience: split [`validate`] output into `(errors, warnings)`.
pub fn partition(
    diagnostics: &[TimelineApiDiagnostic],
) -> (Vec<&TimelineApiDiagnostic>, Vec<&TimelineApiDiagnostic>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for d in diagnostics {
        match d.severity {
            Severity::Error => errors.push(d),
            Severity::Warning => warnings.push(d),
        }
    }
    (errors, warnings)
}

fn check_unique_names(api: &TimelineApi, out: &mut Vec<TimelineApiDiagnostic>) {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, track) in api.track_types.iter().enumerate() {
        if let Some(first) = seen.insert(track.name.as_str(), i) {
            out.push(TimelineApiDiagnostic::error(
                format!(
                    "duplicate track type name '{}' at indices {} and {}",
                    track.name, first, i
                ),
                Some(i),
            ));
        }
    }
}

fn check_unique_binders(api: &TimelineApi, out: &mut Vec<TimelineApiDiagnostic>) {
    // Two track types may legitimately share a binder when the schema author intentionally
    // points both at the same implementation, but that is unusual and the validator surfaces
    // it as a warning so the duplication must be reviewed.
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, track) in api.track_types.iter().enumerate() {
        if let Some(first) = seen.insert(track.binder.as_str(), i) {
            out.push(TimelineApiDiagnostic::warning(
                format!(
                    "binder '{}' is shared by track types at indices {} and {} -- intentional?",
                    track.binder, first, i
                ),
                Some(i),
            ));
        }
    }
}

fn check_required_fields(api: &TimelineApi, out: &mut Vec<TimelineApiDiagnostic>) {
    for (i, track) in api.track_types.iter().enumerate() {
        if track.binder.is_empty() {
            out.push(TimelineApiDiagnostic::error(
                format!("track '{}' is missing required field 'binder'", track.name),
                Some(i),
            ));
        }

        // Value tracks: must have value_type. Built-ins are exempt because the binder body
        // determines the shape (Activation has no curve, MethodCall has no curve, Audio's
        // payload is the asset, not a curve).
        if !track.builtin && track.value_type.is_none() {
            out.push(TimelineApiDiagnostic::error(
                format!(
                    "track '{}' is not builtin but is missing 'value_type'; value tracks must declare their sampled type",
                    track.name
                ),
                Some(i),
            ));
        }

        // Non-builtin tracks need a target component to write into.
        if !track.builtin && track.target_component.is_none() {
            out.push(TimelineApiDiagnostic::error(
                format!(
                    "track '{}' is not builtin but is missing 'target_component'",
                    track.name
                ),
                Some(i),
            ));
        }
    }
}

/// For the known Transform mappings, the value_type must match the property's expected type.
/// This catches `target_property = "translation"` with `value_type = "Quat"` and other
/// obviously-wrong pairings without requiring a full component-API model integration.
fn check_known_property_types(api: &TimelineApi, out: &mut Vec<TimelineApiDiagnostic>) {
    for (i, track) in api.track_types.iter().enumerate() {
        let Some(component) = track.target_component.as_deref() else {
            continue;
        };
        let Some(property) = track.target_property.as_deref() else {
            continue;
        };
        let Some(value_type) = track.value_type.as_deref() else {
            continue;
        };

        let expected = match (component, property) {
            ("Transform3D", "translation") => Some("Vec3"),
            ("Transform3D", "rotation") => Some("Quat"),
            ("Transform3D", "scale") => Some("Vec3"),
            _ => None,
        };

        if let Some(expected_type) = expected {
            if expected_type != value_type {
                out.push(TimelineApiDiagnostic::error(
                    format!(
                        "track '{}' targets {component}.{property} which is {expected_type}, but value_type is '{value_type}'",
                        track.name
                    ),
                    Some(i),
                ));
            }
        }
    }
}

fn check_supported_codegen_templates(api: &TimelineApi, out: &mut Vec<TimelineApiDiagnostic>) {
    for (i, track) in api.track_types.iter().enumerate() {
        if is_supported_codegen_track(track) || is_hand_written_track(&track.name) {
            continue;
        }

        out.push(TimelineApiDiagnostic::error(
            format!(
                "track '{}' has no generated binder template or hand-written binder",
                track.name
            ),
            Some(i),
        ));
    }
}

fn is_supported_codegen_track(track: &crate::timeline_loader::TrackTypeDef) -> bool {
    matches!(
        (
            track.name.as_str(),
            track.target_component.as_deref(),
            track.target_property.as_deref()
        ),
        (
            "TransformPosition",
            Some("Transform3D"),
            Some("translation")
        ) | ("TransformRotation", Some("Transform3D"), Some("rotation"))
            | ("TransformScale", Some("Transform3D"), Some("scale"))
            | ("Activation", _, _)
    )
}

fn is_hand_written_track(track_name: &str) -> bool {
    matches!(
        track_name,
        "MethodCall"
            | "Audio"
            | "AnimationOverride"
            | "Control"
            | "NestedTimeline"
            | "CameraCut"
            | "CameraBlend"
            | "Playable"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline_loader::parse;

    fn parse_api(toml: &str) -> TimelineApi {
        parse(toml, "test".into()).unwrap()
    }

    #[test]
    fn shipped_timeline_toml_validates_clean() {
        let crate_root = env!("CARGO_MANIFEST_DIR");
        let path = std::path::Path::new(crate_root).join("api/timeline/timeline.toml");
        let api = crate::timeline_loader::load(&path).unwrap();
        let diagnostics = validate(&api);
        let (errors, _) = partition(&diagnostics);
        assert!(
            errors.is_empty(),
            "shipped timeline.toml must produce no errors; got: {:?}",
            errors
        );
    }

    #[test]
    fn duplicate_track_names_emit_error() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "Pos"
            builtin = true
            binder = "FirstBinder"

            [[track_types]]
            name = "Pos"
            builtin = true
            binder = "SecondBinder"
            "#,
        );
        let d = validate(&api);
        assert!(d.iter().any(|e| matches!(e.severity, Severity::Error)
            && e.message.contains("duplicate track type name")));
    }

    #[test]
    fn missing_value_type_on_non_builtin_emits_error() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "Custom"
            target_component = "MyComponent"
            target_property = "field"
            binder = "CustomBinder"
            "#,
        );
        let d = validate(&api);
        assert!(d
            .iter()
            .any(|e| matches!(e.severity, Severity::Error)
                && e.message.contains("missing 'value_type'")));
    }

    #[test]
    fn missing_target_component_on_non_builtin_emits_error() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "Custom"
            value_type = "Vec3"
            binder = "CustomBinder"
            "#,
        );
        let d = validate(&api);
        assert!(d
            .iter()
            .any(|e| matches!(e.severity, Severity::Error)
                && e.message.contains("'target_component'")));
    }

    #[test]
    fn transform_translation_with_quat_value_type_emits_error() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "WrongType"
            target_component = "Transform3D"
            target_property = "translation"
            value_type = "Quat"
            binder = "WrongBinder"
            "#,
        );
        let d = validate(&api);
        assert!(d.iter().any(|e| matches!(e.severity, Severity::Error)
            && e.message
                .contains("which is Vec3, but value_type is 'Quat'")));
    }

    #[test]
    fn shared_binder_emits_warning() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "A"
            builtin = true
            binder = "Shared"

            [[track_types]]
            name = "B"
            builtin = true
            binder = "Shared"
            "#,
        );
        let d = validate(&api);
        assert!(d.iter().any(|e| matches!(e.severity, Severity::Warning)
            && e.message.contains("is shared by track types")));
    }

    #[test]
    fn unsupported_codegen_track_emits_error() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "Unsupported"
            builtin = true
            binder = "UnsupportedBinder"
            "#,
        );
        let d = validate(&api);
        assert!(d.iter().any(|e| matches!(e.severity, Severity::Error)
            && e.message.contains("no generated binder template")));
    }

    #[test]
    fn partition_separates_errors_and_warnings() {
        let api = parse_api(
            r#"
            [[track_types]]
            name = "X"
            builtin = true
            binder = "Shared"

            [[track_types]]
            name = "X"
            builtin = true
            binder = "Shared"
            "#,
        );
        let d = validate(&api);
        let (errors, warnings) = partition(&d);
        assert!(!errors.is_empty());
        assert!(!warnings.is_empty());
    }
}
