//! Editor-only `SettingValueKind::NameReference` scope registry and target diagnostics.

use std::collections::BTreeSet;
use std::path::Path;

/// One selectable named choice supplied by an editor [`ZoneNameScopeProvider`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZoneNameChoice {
    pub value: String,
    pub label: String,
    pub detail: String,
}

impl ZoneNameChoice {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            detail: String::new(),
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

/// Editor-only provider supplying named targets for a `NameReference` `name_scope`.
///
/// Package editors (for example `"audio.bus"`) register providers into
/// `acacia_editor_protocol::EditorRegistry` from their `register` function.
/// Core `acacia-zone` and C#/C ABI runtime surfaces carry no editor scope state.
#[derive(Clone, Copy)]
pub struct ZoneNameScopeProvider {
    pub package: &'static str,
    pub scope: &'static str,
    pub choices: fn(&Path) -> Vec<ZoneNameChoice>,
}

/// Resolution state of a `NameReference` value against registered scope providers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ZoneNameDiagnostic {
    Unscoped,
    NoProvider { scope: String },
    Valid { scope: String },
    MissingTarget { scope: String, target: String },
}

impl ZoneNameDiagnostic {
    pub fn message(&self) -> Option<String> {
        match self {
            Self::Unscoped | Self::NoProvider { .. } | Self::Valid { .. } => None,
            Self::MissingTarget { scope, target } => Some(format!("Missing target '{target}' in scope '{scope}'")),
        }
    }
}

/// Returns all [`ZoneNameScopeProvider`] entries registered in the global editor registry.
pub fn registered_providers() -> &'static [ZoneNameScopeProvider] {
    acacia_editor_protocol::editor_registry().entries::<ZoneNameScopeProvider>()
}

/// Resolves whether a provider exists for `scope` and collects its sorted, deduplicated choices.
pub fn resolve_choices(
    providers: &[ZoneNameScopeProvider],
    project_dir: Option<&Path>,
    scope: &str,
) -> (bool, Vec<ZoneNameChoice>) {
    let matching: Vec<&ZoneNameScopeProvider> = providers.iter().filter(|provider| provider.scope == scope).collect();
    if matching.is_empty() {
        return (false, Vec::new());
    }
    let Some(root) = project_dir else {
        return (true, Vec::new());
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for provider in matching {
        for choice in (provider.choices)(root) {
            if !choice.value.is_empty() && seen.insert(choice.value.clone()) {
                out.push(choice);
            }
        }
    }
    out.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.value.cmp(&b.value)));
    (true, out)
}

/// Resolves choices for `scope` against the global editor registry.
pub fn registered_choices(project_dir: Option<&Path>, scope: &str) -> (bool, Vec<ZoneNameChoice>) {
    resolve_choices(registered_providers(), project_dir, scope)
}

/// Evaluates whether `target` resolves in `scope` against `providers`.
pub fn diagnose_target(
    providers: &[ZoneNameScopeProvider],
    project_dir: Option<&Path>,
    scope: Option<&str>,
    target: &str,
) -> ZoneNameDiagnostic {
    let Some(scope) = scope.filter(|s| !s.is_empty()) else {
        return ZoneNameDiagnostic::Unscoped;
    };
    let (has_provider, choices) = resolve_choices(providers, project_dir, scope);
    if !has_provider {
        return ZoneNameDiagnostic::NoProvider {
            scope: scope.to_string(),
        };
    }
    if target.is_empty() || choices.iter().any(|choice| choice.value == target) {
        return ZoneNameDiagnostic::Valid {
            scope: scope.to_string(),
        };
    }
    ZoneNameDiagnostic::MissingTarget {
        scope: scope.to_string(),
        target: target.to_string(),
    }
}

/// Evaluates `target` against the global editor registry.
pub fn diagnose_registered_target(project_dir: Option<&Path>, scope: Option<&str>, target: &str) -> ZoneNameDiagnostic {
    diagnose_target(registered_providers(), project_dir, scope, target)
}
