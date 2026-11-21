use std::collections::BTreeSet;

const BENCH_VALUE_OPTIONS: &[&str] = &["--allow-unavailable", "--repeat", "--baseline", "--reason"];
use super::schema::CAPABILITIES;
const DEFAULT_REPEAT: usize = 5;
const MAX_REPEAT: usize = 30;

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    color = clap::ColorChoice::Never
)]
struct BenchArgs {
    #[arg(long = "allow-unavailable")]
    allowed_unavailable: Vec<String>,
    #[arg(long, value_parser = parse_repeat)]
    repeat: Option<usize>,
    #[arg(long, value_parser = parse_baseline_name)]
    baseline: Option<String>,
    #[arg(long)]
    reason: Option<String>,
    #[arg(long)]
    set_baseline: bool,
    #[arg(long)]
    quiet: bool,
    #[arg(long)]
    help: bool,
    #[arg(value_name = "SET")]
    set: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) struct BenchOptions {
    pub(super) set: String,
    pub(super) allowed_unavailable: BTreeSet<String>,
    pub(super) repeat: usize,
    pub(super) baseline: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) set_baseline: bool,
    pub(super) quiet: bool,
    pub(super) help: bool,
}

impl BenchOptions {
    pub(super) fn parse(action: &str, args: Vec<String>) -> Result<Self, String> {
        let clap_args = acacia_dev_support::prepare_clap_args(&args, BENCH_VALUE_OPTIONS);
        let parsed =
            acacia_dev_support::parse_clap::<BenchArgs>(&format!("bench {action}"), &clap_args)?;
        if !parsed.help {
            if action != "run"
                && (parsed.repeat.is_some()
                    || parsed.quiet
                    || !parsed.allowed_unavailable.is_empty())
            {
                return Err(format!("bench {action} does not use run options"));
            }
            if !matches!(action, "run" | "compare") && parsed.baseline.is_some() {
                return Err(format!("bench {action} does not use --baseline"));
            }
            if action == "check" && parsed.set.is_some() {
                return Err("unexpected argument to bench check".into());
            }
        }
        let reason = parsed.reason.map(|value| value.trim().to_owned());
        if parsed.set_baseline && action != "compare" {
            return Err("--set-baseline is only valid with bench compare".to_owned());
        }
        if reason.is_some() && !parsed.set_baseline {
            return Err("--reason requires --set-baseline".to_owned());
        }
        if parsed.set_baseline && reason.as_deref().is_none_or(str::is_empty) && !parsed.help {
            return Err("--set-baseline requires a nonempty --reason".to_owned());
        }
        let mut allowed_unavailable = BTreeSet::new();
        for capability in parsed.allowed_unavailable {
            if !CAPABILITIES.contains(&capability.as_str()) {
                return Err(format!("unknown unavailable capability '{capability}'"));
            }
            if !allowed_unavailable.insert(capability.clone()) {
                return Err(format!("duplicate --allow-unavailable {capability}"));
            }
        }
        Ok(Self {
            set: parsed.set.unwrap_or_else(|| "all".to_owned()),
            allowed_unavailable,
            repeat: parsed.repeat.unwrap_or(DEFAULT_REPEAT),
            baseline: parsed.baseline,
            reason,
            set_baseline: parsed.set_baseline,
            quiet: parsed.quiet,
            help: parsed.help,
        })
    }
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

fn parse_baseline_name(value: &str) -> Result<String, String> {
    let starts_with_alphanumeric = value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric);
    if !starts_with_alphanumeric
        || value.contains("..")
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err("baseline names must start with an ASCII letter or digit and contain only letters, digits, '-', '_' or single '.' characters".to_owned());
    }
    Ok(value.to_owned())
}

#[cfg(test)]
#[path = "../tests/bench/options/mod.rs"]
mod tests;
