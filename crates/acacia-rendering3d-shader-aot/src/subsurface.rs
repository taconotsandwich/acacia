use std::path::Path;

pub mod reference;

use reference::{DISTANCES, DIVISIONS, Kernel, SIZE, TEXEL, compact_source};

pub struct OracleResult {
    pub accepted: bool,
    pub signal_storage_bytes: u64,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct Signals {
    pub input: Vec<f64>,
    pub output: Vec<f64>,
    pub error: Vec<f64>,
    pub arithmetic: Vec<f64>,
    pub radius2: Vec<f64>,
}

pub fn check(
    signals: &Signals,
    channel: usize,
    texel: f64,
    require_moment: bool,
    mut report: impl FnMut(std::fmt::Arguments<'_>),
) -> OracleResult {
    let d = f64::from(DISTANCES[channel]);
    let coarse = Kernel::new(d, texel, reference::DIVISIONS[0]).apply(&signals.input, SIZE);
    let reference = Kernel::new(d, texel, reference::DIVISIONS[1]).apply(&signals.input, SIZE);
    let incident: f64 = signals.input.iter().sum();
    let reference_mass: f64 = reference.iter().sum();
    assert!(incident.is_finite() && incident > 0.0);
    let refinement: f64 = coarse.iter().zip(&reference).map(|(a, b)| (a - b).abs()).sum();
    assert!(
        refinement / incident <= 0.0005,
        "independent reference needs refinement: spatialL1/incident={}",
        refinement / incident
    );
    assert!(
        (reference_mass - incident).abs() / incident < 1e-10,
        "padded reference cannot lose mass at the boundary"
    );
    let outgoing: f64 = signals.output.iter().sum();
    let reduction = 16.0 * f64::EPSILON * signals.input.len() as f64 * (incident + outgoing.abs() + reference_mass);
    let energy_bound = signals.error.iter().sum::<f64>() + reduction;
    assert!(
        energy_bound / incident <= 0.005,
        "energy oracle must be conditioned, error/incident={}",
        energy_bound / incident
    );
    let residual = (outgoing - incident).abs();
    let spatial: f64 = signals.output.iter().zip(&reference).map(|(a, b)| (a - b).abs()).sum();
    let input_second: f64 = signals
        .input
        .iter()
        .zip(&signals.radius2)
        .map(|(v, r)| v * r)
        .sum::<f64>()
        / incident;
    let ref_second = reference.iter().zip(&signals.radius2).map(|(v, r)| v * r).sum::<f64>() / reference_mass;
    let observed_second = signals
        .output
        .iter()
        .zip(&signals.radius2)
        .map(|(v, r)| v * r)
        .sum::<f64>()
        / outgoing;
    let expected_added = ref_second - input_second;
    let observed_added = observed_second - input_second;
    assert!(
        expected_added > d * d,
        "positive resolved per-channel added second moment"
    );
    let moment_refinement = coarse.iter().zip(&signals.radius2).map(|(v, r)| v * r).sum::<f64>() / incident;
    assert!(
        (ref_second - moment_refinement).abs() / expected_added <= 0.0005,
        "independent added moment needs refinement"
    );
    let weighted_error: f64 = signals.error.iter().zip(&signals.radius2).map(|(e, r)| e * r).sum();
    assert!(outgoing > energy_bound);
    let moment_error = (weighted_error
        + observed_second.abs() * energy_bound
        + reduction * signals.radius2.iter().copied().fold(0.0, f64::max))
        / (outgoing - energy_bound);
    let spatial_ratio = (spatial + energy_bound + refinement) / incident;
    let moment_ratio =
        ((observed_added - expected_added).abs() + moment_error + (ref_second - moment_refinement).abs())
            / expected_added;
    // Diagnostic decomposition only: the original verdict below is unchanged.
    let arithmetic_sum: f64 = signals.arithmetic.iter().sum();
    let arithmetic_weighted: f64 = signals
        .arithmetic
        .iter()
        .zip(&signals.radius2)
        .map(|(e, r)| e * r)
        .sum();
    let storage_sum = signals.error.iter().sum::<f64>() - arithmetic_sum;
    let storage_weighted = weighted_error - arithmetic_weighted;
    let max_radius2 = signals.radius2.iter().copied().fold(0.0, f64::max);
    let denominator = outgoing - energy_bound;
    let storage_moment_error = (storage_weighted + observed_second.abs() * storage_sum) / denominator;
    let arithmetic_moment_error = (arithmetic_weighted + observed_second.abs() * arithmetic_sum) / denominator;
    let reduction_moment_error = reduction * (max_radius2 + observed_second.abs()) / denominator;
    let reference_moment_error = (ref_second - moment_refinement).abs();
    let centered_weighted: f64 = signals
        .error
        .iter()
        .zip(&signals.radius2)
        .map(|(e, r)| e * (r - observed_second).abs())
        .sum();
    let centered_moment_error = centered_weighted / denominator + reduction_moment_error;
    let centered_ratio =
        ((observed_added - expected_added).abs() + centered_moment_error + reference_moment_error) / expected_added;
    report(format_args!(
        "SSS moment diagnostic c{channel}: input_M2={input_second}, observed_M2={observed_second}, reference_M2={ref_second}, FP16_energy_error={storage_sum}, F32_energy_error={arithmetic_sum}, f64_reduction={reduction}, FP16_weighted_error={storage_weighted}, F32_weighted_error={arithmetic_weighted}, FP16_normalized_moment_error={}, F32_normalized_moment_error={}, f64_normalized_moment_error={}, reference_normalized_moment_error={}, raw_normalized_M2_error={}, current_ratio={moment_ratio}, provisional_centered_weighted_error={centered_weighted}, provisional_centered_ratio={centered_ratio}",
        storage_moment_error / expected_added,
        arithmetic_moment_error / expected_added,
        reduction_moment_error / expected_added,
        reference_moment_error / expected_added,
        (observed_added - expected_added).abs() / expected_added
    ));
    let good = residual <= energy_bound && spatial_ratio <= 0.02 && (!require_moment || moment_ratio <= 0.05);
    report(format_args!(
        "SSS finite c{channel}: incident={incident}, outgoing={outgoing}, energy_residual={residual}, energy_bound={energy_bound}, reference_L1={refinement}, normalized_spatial_L1_with_error={spatial_ratio}, added_moment_m2={observed_added}, reference_added_m2={expected_added}, normalized_moment_error_with_bound={moment_ratio}, moment_enforced={require_moment}, accepted={good}",
    ));
    OracleResult {
        accepted: good,
        signal_storage_bytes: ((signals.input.len() * 5 + reference.len() + coarse.len()) * std::mem::size_of::<f64>())
            as u64,
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
pub struct Fixture {
    pub source: Vec<f64>,
    pub signals: [Signals; 3],
}

/// Why preparing or loading a subsurface oracle fixture failed.
#[derive(Debug)]
pub enum SubsurfaceFixtureError {
    InvalidDestination {
        path: std::path::PathBuf,
    },
    CreateDirectory {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    Serialize(serde_json::Error),
    WriteFixture {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    ReadFixture {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    ParseFixture {
        path: std::path::PathBuf,
        source: serde_json::Error,
    },
    SourceChanged,
    InvalidSignals,
}

impl std::fmt::Display for SubsurfaceFixtureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDestination { .. } => {
                f.write_str("subsurface oracle preparation requires a fresh absolute directory")
            }
            Self::CreateDirectory { path, source } => write!(f, "create {}: {source}", path.display()),
            Self::Serialize(source) => write!(f, "serialize subsurface fixture: {source}"),
            Self::WriteFixture { path, source } => write!(f, "write {}: {source}", path.display()),
            Self::ReadFixture { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::ParseFixture { path, source } => write!(f, "parse {}: {source}", path.display()),
            Self::SourceChanged => f.write_str("prepared subsurface source changed"),
            Self::InvalidSignals => f.write_str("prepared subsurface oracle shape or values are invalid"),
        }
    }
}

impl std::error::Error for SubsurfaceFixtureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateDirectory { source, .. }
            | Self::WriteFixture { source, .. }
            | Self::ReadFixture { source, .. } => Some(source),
            Self::Serialize(source) | Self::ParseFixture { source, .. } => Some(source),
            Self::InvalidDestination { .. } | Self::SourceChanged | Self::InvalidSignals => None,
        }
    }
}

pub fn prepare(destination: &Path) -> Result<(), SubsurfaceFixtureError> {
    if !destination.is_absolute() || destination.exists() {
        return Err(SubsurfaceFixtureError::InvalidDestination {
            path: destination.to_path_buf(),
        });
    }
    let source = compact_source();
    let signals = std::array::from_fn(|channel| {
        let input = source.clone();
        let output = Kernel::new(f64::from(DISTANCES[channel]), TEXEL, DIVISIONS[1]).apply(&input, SIZE);
        let radius2 = (0..SIZE * SIZE)
            .map(|index| {
                let x = ((index % SIZE) as f64 + 0.5 - SIZE as f64 / 2.0) * TEXEL;
                let y = ((index / SIZE) as f64 + 0.5 - SIZE as f64 / 2.0) * TEXEL;
                x * x + y * y
            })
            .collect();
        Signals {
            input,
            output,
            radius2,
            error: vec![0.0; SIZE * SIZE],
            arithmetic: vec![0.0; SIZE * SIZE],
        }
    });
    for (channel, signals) in signals.iter().enumerate() {
        assert!(check(signals, channel, TEXEL, true, |_| {}).accepted);
    }
    std::fs::create_dir_all(destination).map_err(|source| SubsurfaceFixtureError::CreateDirectory {
        path: destination.to_path_buf(),
        source,
    })?;
    let fixture_path = destination.join("signals.json");
    let encoded = serde_json::to_vec(&Fixture { source, signals }).map_err(SubsurfaceFixtureError::Serialize)?;
    std::fs::write(&fixture_path, encoded).map_err(|source| SubsurfaceFixtureError::WriteFixture {
        path: fixture_path,
        source,
    })
}

pub fn load(destination: &Path) -> Result<Fixture, SubsurfaceFixtureError> {
    let fixture_path = destination.join("signals.json");
    let bytes = std::fs::read(&fixture_path).map_err(|source| SubsurfaceFixtureError::ReadFixture {
        path: fixture_path.clone(),
        source,
    })?;
    let fixture: Fixture = serde_json::from_slice(&bytes).map_err(|source| SubsurfaceFixtureError::ParseFixture {
        path: fixture_path,
        source,
    })?;
    if fixture.source != compact_source() {
        return Err(SubsurfaceFixtureError::SourceChanged);
    }
    for signals in &fixture.signals {
        if signals.input != fixture.source
            || [&signals.output, &signals.error, &signals.arithmetic, &signals.radius2]
                .iter()
                .any(|values| values.len() != SIZE * SIZE || values.iter().any(|value| !value.is_finite()))
        {
            return Err(SubsurfaceFixtureError::InvalidSignals);
        }
    }
    Ok(fixture)
}
