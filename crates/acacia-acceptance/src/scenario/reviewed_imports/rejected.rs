use std::path::{Path, PathBuf};

use acacia_import::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
    ProjectImportService,
};

use super::publication::{PublicationCounts, PublicationProjection};
use crate::{ObservationUnit, ObservationValue, ScenarioExecutionId};

const FAILURE_CASE_MAP: &str = "unsupported-extension=>Preparation/InvalidInput; \
malformed-gltf=>Analysis/ImporterRejected; \
missing-dependency=>Analysis/ImporterRejected";
const CONTEXT_CASE_MAP: &str = "unsupported-extension=>no source key, asset ID, importer; \
malformed-gltf=>malformed source key, asset ID, gltf importer; \
missing-dependency=>source key, asset ID, gltf importer";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RejectedImportCase {
    UnsupportedExtension,
    MalformedGltf,
    MissingDependency,
}

impl RejectedImportCase {
    pub(super) fn from_execution(execution: &ScenarioExecutionId) -> Result<Self, String> {
        let case = execution.case_id().ok_or_else(|| {
            format!("reviewed rejected-import execution `{execution}` has no Outline case identity")
        })?;
        match case.as_str() {
            "unsupported-extension" => Ok(Self::UnsupportedExtension),
            "malformed-gltf" => Ok(Self::MalformedGltf),
            "missing-dependency" => Ok(Self::MissingDependency),
            other => Err(format!(
                "reviewed rejected-import binding does not own case `{other}`"
            )),
        }
    }

    pub(super) const fn input_text(self) -> &'static str {
        match self {
            Self::UnsupportedExtension => "unsupported file extension",
            Self::MalformedGltf => "malformed glTF",
            Self::MissingDependency => "glTF with one missing buffer",
        }
    }

    pub(super) const fn file_name(self) -> &'static str {
        match self {
            Self::UnsupportedExtension => "reviewed.unsupported",
            Self::MalformedGltf => "malformed.gltf",
            Self::MissingDependency => "missing-dependency.gltf",
        }
    }

    const fn case_id(self) -> &'static str {
        match self {
            Self::UnsupportedExtension => "unsupported-extension",
            Self::MalformedGltf => "malformed-gltf",
            Self::MissingDependency => "missing-dependency",
        }
    }

    const fn phase(self) -> ImportFailurePhase {
        match self {
            Self::UnsupportedExtension => ImportFailurePhase::Preparation,
            Self::MalformedGltf | Self::MissingDependency => ImportFailurePhase::Analysis,
        }
    }

    const fn phase_text(self) -> &'static str {
        match self.phase() {
            ImportFailurePhase::Preparation => "Preparation",
            ImportFailurePhase::Analysis => "Analysis",
            _ => "unexpected-phase",
        }
    }

    const fn kind(self) -> ImportFailureKind {
        match self {
            Self::UnsupportedExtension => ImportFailureKind::InvalidInput,
            Self::MalformedGltf | Self::MissingDependency => ImportFailureKind::ImporterRejected,
        }
    }

    const fn kind_text(self) -> &'static str {
        match self.kind() {
            ImportFailureKind::InvalidInput => "InvalidInput",
            ImportFailureKind::ImporterRejected => "ImporterRejected",
            _ => "unexpected-kind",
        }
    }

    pub(super) const fn declared_context(self) -> &'static str {
        match self {
            Self::UnsupportedExtension => "no source key, asset ID, or importer identity",
            Self::MalformedGltf => "malformed source key, asset ID, and gltf importer",
            Self::MissingDependency => "source key, asset ID, and gltf importer",
        }
    }

    fn source_key(self) -> Option<&'static str> {
        match self {
            Self::UnsupportedExtension => None,
            Self::MalformedGltf => Some("project://assets/malformed.gltf"),
            Self::MissingDependency => Some("project://assets/missing-dependency.gltf"),
        }
    }

    const fn importer(self) -> Option<&'static str> {
        match self {
            Self::UnsupportedExtension => None,
            Self::MalformedGltf | Self::MissingDependency => Some("gltf"),
        }
    }

    const fn has_asset_id(self) -> bool {
        !matches!(self, Self::UnsupportedExtension)
    }
}

#[derive(Debug)]
pub(super) struct RejectedImportPreparation {
    pub(super) source: PathBuf,
    pub(super) before: PublicationProjection,
}

#[derive(Debug)]
pub(super) struct RejectedImportObservation {
    case: RejectedImportCase,
    failure: Option<FailureProjection>,
    before: PublicationProjection,
    after: PublicationProjection,
    counts: PublicationCounts,
}

#[derive(Debug)]
struct FailureProjection {
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    source_key: Option<String>,
    has_asset_id: bool,
    importer: Option<String>,
}

pub(super) fn prepare(
    project: &Path,
    source: PathBuf,
) -> Result<RejectedImportPreparation, String> {
    Ok(RejectedImportPreparation {
        source,
        before: PublicationProjection::capture(project)?,
    })
}

pub(super) fn execute(
    project: &Path,
    case: RejectedImportCase,
    preparation: RejectedImportPreparation,
    service: &ProjectImportService,
) -> Result<RejectedImportObservation, String> {
    let failure = service
        .import_file(&preparation.source)
        .err()
        .map(FailureProjection::from_failure)
        .transpose()?;
    Ok(RejectedImportObservation {
        case,
        failure,
        before: preparation.before,
        after: PublicationProjection::capture(project)?,
        counts: PublicationCounts::capture(project)?,
    })
}

impl FailureProjection {
    fn from_failure(failure: ImportFailure) -> Result<Self, String> {
        let ImportFailureContext::Source {
            source_key,
            asset_id,
            importer_id,
            ..
        } = failure.context()
        else {
            return Err(format!(
                "reviewed rejected import returned non-source context {:?}",
                failure.context()
            ));
        };
        Ok(Self {
            phase: failure.phase(),
            kind: failure.kind(),
            source_key: source_key.as_ref().map(ToString::to_string),
            has_asset_id: asset_id.is_some(),
            importer: importer_id.clone(),
        })
    }
}

impl RejectedImportObservation {
    pub(super) fn failure_observation(
        &self,
        declared_phase: &str,
        declared_kind: &str,
    ) -> Result<(&'static str, ObservationValue), String> {
        if declared_phase != self.case.phase_text() || declared_kind != self.case.kind_text() {
            return Err(format!(
                "reviewed rejected-import row `{}` declares {declared_phase}/{declared_kind}, \
                 expected {}/{}",
                self.case.case_id(),
                self.case.phase_text(),
                self.case.kind_text()
            ));
        }
        let value = match self.failure.as_ref() {
            Some(failure)
                if failure.phase == self.case.phase() && failure.kind == self.case.kind() =>
            {
                FAILURE_CASE_MAP.to_owned()
            }
            Some(failure) => format!(
                "{}=>{:?}/{:?}",
                self.case.case_id(),
                failure.phase,
                failure.kind
            ),
            None => format!("{}=>import-succeeded", self.case.case_id()),
        };
        Ok(("failure.case-map", ObservationValue::Text(value)))
    }

    pub(super) fn context_observation(
        &self,
        declared_context: &str,
    ) -> Result<(&'static str, ObservationValue), String> {
        if declared_context != self.case.declared_context() {
            return Err(format!(
                "reviewed rejected-import row `{}` declares context `{declared_context}`, \
                 expected `{}`",
                self.case.case_id(),
                self.case.declared_context()
            ));
        }
        let matches = self.failure.as_ref().is_some_and(|failure| {
            failure.source_key.as_deref() == self.case.source_key()
                && failure.has_asset_id == self.case.has_asset_id()
                && failure.importer.as_deref() == self.case.importer()
        });
        let value = if matches {
            CONTEXT_CASE_MAP.to_owned()
        } else {
            match self.failure.as_ref() {
                Some(failure) => format!(
                    "{}=>source-key={:?}, asset-id-present={}, importer={:?}",
                    self.case.case_id(),
                    failure.source_key,
                    failure.has_asset_id,
                    failure.importer
                ),
                None => format!("{}=>import-succeeded", self.case.case_id()),
            }
        };
        Ok(("source-context.case-map", ObservationValue::Text(value)))
    }

    pub(super) fn publication_observations(
        &self,
    ) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
        if self.before != self.after {
            return Err(format!(
                "rejected import case `{}` changed the full publication projection: \
                 before={:?}; after={:?}",
                self.case.case_id(),
                self.before,
                self.after
            ));
        }
        Ok(vec![
            count("publication.registry-count", self.counts.registry),
            count("publication.manifest-count", self.counts.manifest),
            count("publication.object-count", self.counts.objects),
            count(
                "publication.imported-source-count",
                self.counts.imported_sources,
            ),
            count("publication.dependency-count", self.counts.dependencies),
            count("publication.staging-count", self.counts.staging),
        ])
    }
}

fn count(id: &'static str, value: u64) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Count, ObservationValue::U64(value))
}
