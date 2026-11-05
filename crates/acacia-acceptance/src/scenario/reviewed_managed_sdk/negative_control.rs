use acacia_validation::{MutationOutcome, NegativeControlId};

use crate::{
    ObservationId, ObservationUnit, ObservationValue, ObservedObservation, ScenarioArtifactSet,
};

use super::{
    ArchiveMutation, DOTNET_ROOT_PROJECTION, EXECUTABLE_PROJECTION, ManagedSdkExecution,
    ManagedSdkFixture, REJECTION_PROJECTION, ReviewedManagedSdkScenario, exact_count,
    invocation_projection, qualify_executables, rejection_projection,
};
use crate::scenario::ScenarioScope;

const PROVISION_CONTROL: &str = "control.managed-sdk-provision.uses-poison-host";
const REJECTION_CONTROL: &str = "control.managed-sdk-rejection.publishes-untrusted-archive";

pub(super) fn record(
    scope: &mut ScenarioScope,
    scenario: ReviewedManagedSdkScenario,
    fixture: &ManagedSdkFixture,
    execution: &ManagedSdkExecution,
    mutation: Option<ArchiveMutation>,
) -> Result<(), String> {
    let (control_id, observations) = match scenario {
        ReviewedManagedSdkScenario::Provision => (
            PROVISION_CONTROL,
            provision_observations(fixture, execution)?,
        ),
        ReviewedManagedSdkScenario::Rejection => (
            REJECTION_CONTROL,
            rejection_observations(fixture, execution, mutation)?,
        ),
        _ => {
            return Err(format!(
                "managed SDK negative control does not belong to {scenario:?}"
            ));
        }
    };
    scope.record_negative_control(
        &NegativeControlId::parse(control_id).map_err(|error| error.to_string())?,
        MutationOutcome::Caught,
        Some(observations),
        ScenarioArtifactSet::default(),
    )
}

fn provision_observations(
    fixture: &ManagedSdkFixture,
    execution: &ManagedSdkExecution,
) -> Result<Vec<ObservedObservation>, String> {
    require_projection(
        invocation_projection(fixture, execution, false),
        EXECUTABLE_PROJECTION,
        "managed executable control baseline",
    )?;
    require_projection(
        invocation_projection(fixture, execution, true),
        DOTNET_ROOT_PROJECTION,
        "managed DOTNET_ROOT control baseline",
    )?;
    let mut invocations = fixture
        .dotnet_invocations()?
        .into_iter()
        .filter(|invocation| invocation.arguments.trim() != "--version")
        .collect::<Vec<_>>();
    let poison = fixture.poison_executable();
    for invocation in &mut invocations {
        invocation.executable.clone_from(&poison);
    }
    let mutated_executable =
        qualify_executables(fixture, &invocations, &fixture.canonical_cache_root()?);
    reject_surviving_projection(
        &mutated_executable,
        EXECUTABLE_PROJECTION,
        PROVISION_CONTROL,
    )?;
    observations([
        (
            "distribution-request.count",
            ObservationUnit::Count,
            exact_count(1, fixture.request_count()),
        ),
        (
            "published-installation.count",
            ObservationUnit::Count,
            exact_count(1, fixture.published_installations()),
        ),
        (
            "managed-host.executable",
            ObservationUnit::Unitless,
            mutated_executable,
        ),
        (
            "managed-host.dotnet-root",
            ObservationUnit::Unitless,
            ObservationValue::Text(DOTNET_ROOT_PROJECTION.to_owned()),
        ),
        (
            "poison-invocation.count",
            ObservationUnit::Count,
            exact_count(0, fixture.poison_invocations()),
        ),
    ])
}

fn rejection_observations(
    fixture: &ManagedSdkFixture,
    execution: &ManagedSdkExecution,
    mutation: Option<ArchiveMutation>,
) -> Result<Vec<ObservedObservation>, String> {
    let mutation = mutation.ok_or_else(|| "rejection control has no mutation".to_owned())?;
    let class = rejection_class(mutation)?;
    let baseline = super::rejection_value(execution, Some(mutation), class);
    require_projection(baseline, REJECTION_PROJECTION, "rejection control baseline")?;
    let mutated_rejection = rejection_projection(
        Some(0),
        "published the reviewed untrusted SDK archive",
        Some(mutation),
        class,
    );
    reject_surviving_projection(&mutated_rejection, REJECTION_PROJECTION, REJECTION_CONTROL)?;
    observations([
        (
            "provisioning.rejection",
            ObservationUnit::Unitless,
            mutated_rejection,
        ),
        (
            "published-installation.count",
            ObservationUnit::Count,
            ObservationValue::U64(1),
        ),
        (
            "escape-entry.count",
            ObservationUnit::Count,
            exact_count(0, fixture.escape_entries()),
        ),
        (
            "partial-staging-artifact.count",
            ObservationUnit::Count,
            exact_count(0, fixture.partial_staging_artifacts()),
        ),
        (
            "poison-invocation.count",
            ObservationUnit::Count,
            exact_count(0, fixture.poison_invocations()),
        ),
    ])
}

fn observations<const N: usize>(
    values: [(&'static str, ObservationUnit, ObservationValue); N],
) -> Result<Vec<ObservedObservation>, String> {
    values
        .into_iter()
        .map(|(id, unit, value)| {
            Ok(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))
        })
        .collect()
}

fn require_projection(
    observed: ObservationValue,
    expected: &str,
    label: &str,
) -> Result<(), String> {
    if observed == ObservationValue::Text(expected.to_owned()) {
        Ok(())
    } else {
        Err(format!("{label} did not qualify: {observed:?}"))
    }
}

fn reject_surviving_projection(
    observed: &ObservationValue,
    expected: &str,
    control_id: &str,
) -> Result<(), String> {
    if observed == &ObservationValue::Text(expected.to_owned()) {
        Err(format!(
            "managed SDK negative control `{control_id}` survived"
        ))
    } else {
        Ok(())
    }
}

fn rejection_class(mutation: ArchiveMutation) -> Result<&'static str, String> {
    match mutation {
        ArchiveMutation::Sha512Mismatch => Ok("checksum-mismatch"),
        ArchiveMutation::ParentTraversal => Ok("archive"),
        ArchiveMutation::ReportedVersionMismatch => Ok("invalid-install"),
        ArchiveMutation::Valid => Err("rejection control received a valid archive".to_owned()),
    }
}
