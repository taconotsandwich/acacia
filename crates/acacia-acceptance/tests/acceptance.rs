//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

mod steps;

use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use acacia_acceptance::{
    default_features_path, load_features, qualify_acceptance_report, validate_feature_suite,
    AcceptanceWorld, EvidenceOutput, ScenarioEvidenceCollector,
};
use acacia_validation::{EvidenceDigest, RunIdentity};
use cucumber::{writer::Basic, World, WriterExt as _};

/// Environment variable overriding the feature directory, a relocation escape
/// hatch; unset, the runner reads this crate's `tests/features`.
const FEATURES_ENV: &str = "ACACIA_ACCEPTANCE_FEATURES";

fn features_path() -> PathBuf {
    if let Some(dir) = std::env::var_os(FEATURES_ENV) {
        return PathBuf::from(dir);
    }
    default_features_path()
}

fn main() {
    let output = EvidenceOutput::prepare_from_env().unwrap_or_else(|error| {
        eprintln!("acceptance evidence setup failed: {error}");
        std::process::exit(1);
    });
    let features_path = features_path();
    let features = load_features(&features_path).unwrap_or_else(|error| {
        eprintln!("acceptance feature loading failed: {error}");
        std::process::exit(1);
    });
    let metadata = validate_feature_suite(&features, &AcceptanceWorld::collection())
        .unwrap_or_else(|error| {
            eprintln!("{error}");
            std::process::exit(1);
        });
    let collector = ScenarioEvidenceCollector::new(metadata.clone()).unwrap_or_else(|error| {
        eprintln!("acceptance evidence metadata failed: {error}");
        std::process::exit(1);
    });
    let human_writer = Basic::stdout::<AcceptanceWorld>().fail_on_skipped();
    let evidence_writer = collector.writer().assert_normalized();

    let writer = futures::executor::block_on(
        AcceptanceWorld::cucumber()
            .max_concurrent_scenarios(1)
            .with_writer(human_writer.tee::<AcceptanceWorld, _>(evidence_writer))
            .run(features_path.clone()),
    );
    drop(writer);

    let report = collector.finish().unwrap_or_else(|error| {
        emit_marker(&error.marker());
        eprintln!("acceptance evidence aggregation failed: {error}");
        std::process::exit(1);
    });
    let run = qualification_run(&features, &features_path).unwrap_or_else(|error| {
        eprintln!("acceptance run identity failed: {error}");
        std::process::exit(1);
    });
    let revision = run.subject_digest().as_str().to_owned();
    let repository_root = repository_root().unwrap_or_else(|error| {
        eprintln!("acceptance repository root failed: {error}");
        std::process::exit(1);
    });
    let qualification = qualify_acceptance_report(
        &repository_root,
        &metadata,
        &report,
        run,
        &revision,
        &output_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance formal qualification failed: {error}");
        std::process::exit(1);
    });
    if !report.is_success() || !qualification.qualifies_scope() {
        emit_marker(&report.marker());
        if !qualification.qualifies_scope() {
            eprintln!(
                "acceptance scope is not qualified: {}",
                qualification.assessment.outcome().as_str()
            );
        }
        std::process::exit(1);
    }
    output.publish(&report).unwrap_or_else(|error| {
        eprintln!("acceptance evidence publication failed: {error}");
        std::process::exit(1);
    });
    emit_marker(&report.marker());
}

fn repository_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            format!(
                "compile-time manifest directory {} has no workspace root",
                env!("CARGO_MANIFEST_DIR")
            )
        })
}

fn qualification_run(
    features: &[cucumber::gherkin::Feature],
    features_path: &Path,
) -> Result<RunIdentity, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("resolve acceptance executable: {error}"))?;
    let executable_bytes = fs::read(&executable).map_err(|error| {
        format!(
            "read acceptance executable {}: {error}",
            executable.display()
        )
    })?;
    let executable_digest = EvidenceDigest::from_bytes(&executable_bytes);
    let mut subject = Vec::new();
    append_field(&mut subject, executable_digest.as_str().as_bytes());
    for feature in features {
        let path = feature
            .path
            .as_deref()
            .ok_or_else(|| "runner feature has no source path".to_owned())?;
        let bytes =
            fs::read(path).map_err(|error| format!("read feature {}: {error}", path.display()))?;
        append_field(&mut subject, path.to_string_lossy().as_bytes());
        append_field(&mut subject, &bytes);
    }
    let subject_digest = EvidenceDigest::from_bytes(&subject);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("read system clock: {error}"))?
        .as_nanos();
    RunIdentity::new(
        format!("acceptance-{}-{now}", std::process::id()),
        subject_digest,
        executable.display().to_string(),
        format!(
            "{}/{} features={}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            features_path.display()
        ),
    )
    .map_err(|error| format!("construct acceptance run identity: {error}"))
}

fn append_field(buffer: &mut Vec<u8>, value: &[u8]) {
    buffer.extend_from_slice(&(value.len() as u64).to_be_bytes());
    buffer.extend_from_slice(value);
}

fn output_path() -> String {
    std::env::var_os(acacia_acceptance::EVIDENCE_ENV)
        .map(|value| PathBuf::from(value).display().to_string())
        .unwrap_or_else(|| "<missing evidence output>".to_owned())
}

fn emit_marker(marker: &str) {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{marker}").unwrap_or_else(|error| {
        eprintln!("write acceptance evidence marker: {error}");
        std::process::exit(1);
    });
    stdout.flush().unwrap_or_else(|error| {
        eprintln!("flush acceptance evidence marker: {error}");
        std::process::exit(1);
    });
}
