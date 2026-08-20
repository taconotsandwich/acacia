use std::collections::BTreeSet;

const BENCH_VALUE_OPTIONS: &[&str] = &[
    "--allow-unavailable",
    "--baseline",
    "--regression-threshold",
    "--repeat",
    "--spread-bound",
];
const DEFAULT_REGRESSION_THRESHOLD: f64 = 5.0;
const DEFAULT_SPREAD_BOUND: f64 = 15.0;
const DEFAULT_REPEAT: usize = 1;
const MAX_REPEAT: usize = 10;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BaselineMode {
    Record,
    Compare,
}

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct BenchArgs {
    #[arg(long = "allow-unavailable")]
    allowed_unavailable: Vec<String>,
    #[arg(long, value_parser = parse_baseline_mode)]
    baseline: Option<BaselineMode>,
    #[arg(long)]
    help: bool,
    #[arg(long, value_parser = parse_regression_threshold)]
    regression_threshold: Option<f64>,
    #[arg(long, value_parser = parse_regression_threshold)]
    spread_bound: Option<f64>,
    #[arg(long, value_parser = parse_repeat)]
    repeat: Option<usize>,
    #[arg(value_name = "SET")]
    sets: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub(super) struct BenchOptions {
    pub(super) set: String,
    pub(super) allowed_unavailable: BTreeSet<String>,
    pub(super) baseline: Option<BaselineMode>,
    pub(super) regression_threshold: f64,
    pub(super) spread_bound: f64,
    pub(super) repeat: usize,
    pub(super) help: bool,
}

impl BenchOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        if args
            .iter()
            .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
        {
            return Ok(Self {
                set: "all".to_string(),
                allowed_unavailable: BTreeSet::new(),
                baseline: None,
                regression_threshold: DEFAULT_REGRESSION_THRESHOLD,
                spread_bound: DEFAULT_SPREAD_BOUND,
                repeat: DEFAULT_REPEAT,
                help: true,
            });
        }
        let clap_args = acacia_dev_bundle::prepare_clap_args(&args, BENCH_VALUE_OPTIONS);
        let parsed = acacia_dev_bundle::parse_clap::<BenchArgs>("bench", &clap_args)?;
        if parsed.regression_threshold.is_some() && parsed.baseline != Some(BaselineMode::Compare) {
            return Err("--regression-threshold requires --baseline compare".to_string());
        }
        if parsed.spread_bound.is_some() && parsed.baseline != Some(BaselineMode::Compare) {
            return Err("--spread-bound requires --baseline compare".to_string());
        }
        if parsed.repeat.is_some() && parsed.baseline.is_none() {
            return Err("--repeat requires --baseline".to_string());
        }
        let mut sets = parsed.sets.into_iter();
        let set = sets.next();
        if let Some(unexpected) = sets.next() {
            return Err(format!("unexpected bench argument '{unexpected}'"));
        }
        let mut allowed_unavailable = BTreeSet::new();
        for capability in parsed.allowed_unavailable {
            allow_capability(&capability, &mut allowed_unavailable)?;
        }
        Ok(Self {
            set: set.unwrap_or_else(|| "all".to_string()),
            allowed_unavailable,
            baseline: parsed.baseline,
            regression_threshold: parsed
                .regression_threshold
                .unwrap_or(DEFAULT_REGRESSION_THRESHOLD),
            spread_bound: parsed.spread_bound.unwrap_or(DEFAULT_SPREAD_BOUND),
            repeat: parsed.repeat.unwrap_or(DEFAULT_REPEAT),
            help: parsed.help,
        })
    }
}

fn parse_baseline_mode(value: &str) -> Result<BaselineMode, String> {
    match value {
        "record" => Ok(BaselineMode::Record),
        "compare" => Ok(BaselineMode::Compare),
        _ => Err("expected one of: record, compare".to_string()),
    }
}

fn parse_regression_threshold(value: &str) -> Result<f64, String> {
    let threshold = value
        .parse::<f64>()
        .map_err(|_| "expected a finite, non-negative percentage".to_string())?;
    if !threshold.is_finite() || threshold < 0.0 {
        return Err("expected a finite, non-negative percentage".to_string());
    }
    Ok(threshold)
}

fn parse_repeat(value: &str) -> Result<usize, String> {
    let repeat = value
        .parse::<usize>()
        .map_err(|_| format!("expected an integer from 1 to {MAX_REPEAT}"))?;
    if !(1..=MAX_REPEAT).contains(&repeat) {
        return Err(format!("expected an integer from 1 to {MAX_REPEAT}"));
    }
    Ok(repeat)
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum SetSelection {
    Help,
    Set(String),
}

pub(super) fn parse_single_set(args: Vec<String>, command: &str) -> Result<SetSelection, String> {
    match args.as_slice() {
        [] => Ok(SetSelection::Set("all".to_string())),
        [help] if matches!(help.as_str(), "-h" | "--help") => Ok(SetSelection::Help),
        [set] if !set.starts_with('-') => Ok(SetSelection::Set(set.clone())),
        _ => Err(format!("usage: just {command} [set]")),
    }
}

fn allow_capability(capability: &str, allowed: &mut BTreeSet<String>) -> Result<(), String> {
    if capability != "gpu" {
        return Err(format!(
            "unknown unavailable capability '{capability}'; expected gpu"
        ));
    }
    if !allowed.insert(capability.to_string()) {
        return Err(format!("duplicate --allow-unavailable {capability}"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/bench/options/mod.rs"]
mod tests;
