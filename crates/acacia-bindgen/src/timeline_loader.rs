//! TOML schema for the timeline code-generation pipeline.
//!
//! Mirrors the shape documented in the spec (the design notes section 7). The loader is a
//! pure data-binding layer: validation (binding existence, three-way overlap rejection, etc.)
//! lives in the validator emitter and is exercised at build time, not here.
//!

use serde::Deserialize;
use std::path::Path;

/// Errors from loading a timeline TOML file.
#[derive(Debug, thiserror::Error)]
pub enum TimelineLoadError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to parse {path}: {source}")]
    Parse {
        path: String,
        source: toml::de::Error,
    },
}

/// Top-level structure of `timeline.toml`.
#[derive(Debug, Deserialize, Clone)]
pub struct TimelineApi {
    /// Settings block. Defaults to a struct with the empty namespace if absent.
    #[serde(default)]
    pub timeline: TimelineSettings,
    /// Track type definitions, processed in declared order. The position of an entry
    /// determines its [`TrackTypeId`](../../../../dotnet/Acacia/Engine/Timeline/TrackTypeId.cs)
    /// integer value (1-based; zero is the Unbound sentinel).
    #[serde(default, rename = "track_types")]
    pub track_types: Vec<TrackTypeDef>,
}

/// Generator-wide configuration.
#[derive(Debug, Deserialize, Clone, Default)]
pub struct TimelineSettings {
    /// Output namespace for the emitted C# files. Defaults to `Acacia.Engine.Timeline` when
    /// absent so the schema reads cleanly even when settings are omitted.
    #[serde(default)]
    pub namespace: String,
}

/// One track type entry. The combination of fields determines whether the emitted binder
/// targets a component property (typed value tracks) or implements a built-in lifecycle hook
/// (activation, method-call, audio).
#[derive(Debug, Deserialize, Clone)]
pub struct TrackTypeDef {
    /// Human-readable name; appears in TOML node files as `type = "..."` and is also used to
    /// derive the generated enum variant name. Must be a valid C# identifier.
    pub name: String,

    /// True for tracks whose behavior is implemented by hand-written binder code rather than
    /// driven by a component property mapping. Mutually exclusive with `target_component` and
    /// `target_property` in practice, but unenforced at this layer.
    #[serde(default)]
    pub builtin: bool,

    /// Target component type. Empty/None when the track is `builtin = true`.
    #[serde(default)]
    pub target_component: Option<String>,

    /// Target property within `target_component`. Empty/None for built-ins and for
    /// component-targeted tracks that operate on the component as a whole (e.g. Audio).
    #[serde(default)]
    pub target_property: Option<String>,

    /// Value type sampled by the curve (e.g. `Vec3`, `Quat`, `f32`). Required for value tracks.
    #[serde(default)]
    pub value_type: Option<String>,

    /// C# binder class name. Required.
    pub binder: String,
}

/// Load a timeline TOML file from disk.
pub fn load(path: &Path) -> Result<TimelineApi, TimelineLoadError> {
    let content = std::fs::read_to_string(path).map_err(|e| TimelineLoadError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    parse(&content, path.display().to_string())
}

/// Parse a timeline TOML string. Exposed for tests that drive the loader on a literal.
pub fn parse(content: &str, source_path: String) -> Result<TimelineApi, TimelineLoadError> {
    toml::from_str(content).map_err(|e| TimelineLoadError::Parse {
        path: source_path,
        source: e,
    })
}

/// Effective namespace for emission. Falls back to `Acacia.Engine.Timeline` when settings
/// omit the namespace entirely.
pub fn effective_namespace(api: &TimelineApi) -> &str {
    if api.timeline.namespace.is_empty() {
        "Acacia.Engine.Timeline"
    } else {
        api.timeline.namespace.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_SAMPLE: &str = r#"
        [timeline]
        namespace = "Acacia.Engine.Timeline"

        [[track_types]]
        name = "TransformPosition"
        target_component = "LocalTransform"
        target_property = "translation"
        value_type = "Vec3"
        binder = "TransformPositionBinder"

        [[track_types]]
        name = "Activation"
        builtin = true
        binder = "ActivationBinder"
    "#;

    #[test]
    fn parses_typed_and_builtin_tracks() {
        let api = parse(FULL_SAMPLE, "test".into()).expect("parse ok");

        assert_eq!(api.timeline.namespace, "Acacia.Engine.Timeline");
        assert_eq!(api.track_types.len(), 2);

        let pos = &api.track_types[0];
        assert_eq!(pos.name, "TransformPosition");
        assert_eq!(pos.target_component.as_deref(), Some("LocalTransform"));
        assert_eq!(pos.target_property.as_deref(), Some("translation"));
        assert_eq!(pos.value_type.as_deref(), Some("Vec3"));
        assert_eq!(pos.binder, "TransformPositionBinder");
        assert!(!pos.builtin);

        let act = &api.track_types[1];
        assert_eq!(act.name, "Activation");
        assert!(act.builtin);
        assert!(act.target_component.is_none());
        assert!(act.value_type.is_none());
    }

    #[test]
    fn empty_settings_falls_back_to_default_namespace() {
        let api = parse(
            r#"
            [[track_types]]
            name = "X"
            builtin = true
            binder = "XBinder"
            "#,
            "test".into(),
        )
        .expect("parse ok");

        assert_eq!(effective_namespace(&api), "Acacia.Engine.Timeline");
    }

    #[test]
    fn missing_binder_field_is_a_parse_error() {
        let result = parse(
            r#"
            [[track_types]]
            name = "NoBinder"
            "#,
            "test".into(),
        );
        assert!(result.is_err(), "missing binder should fail to parse");
    }

    #[test]
    fn shipped_timeline_toml_parses() {
        // Loads the actual file the build pipeline consumes. Keeps the on-disk and parsed
        // shapes from drifting apart.
        let crate_root = env!("CARGO_MANIFEST_DIR");
        let path = std::path::Path::new(crate_root).join("api/timeline/timeline.toml");
        let api = load(&path).expect("shipped timeline.toml must parse");
        assert!(
            api.track_types.len() >= 7,
            "expected at least 7 built-in track types"
        );
        assert!(api
            .track_types
            .iter()
            .any(|t| t.name == "TransformPosition"));
        assert!(api.track_types.iter().any(|t| t.name == "Audio"));
    }
}
