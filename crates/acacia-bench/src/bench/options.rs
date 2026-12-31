const BENCH_VALUE_OPTIONS: &[&str] = &["--repeat", "--baseline", "--reason", "--engine-profile"];
const DEFAULT_REPEAT: usize = 5;
const MAX_REPEAT: usize = 30;

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    color = clap::ColorChoice::Never
)]
struct BenchArgs {
    #[arg(long, value_parser = parse_repeat)]
    repeat: Option<usize>,
    #[arg(long, value_parser = parse_baseline_name)]
    baseline: Option<String>,
    #[arg(long)]
    reason: Option<String>,
    #[arg(long, value_parser = parse_engine_profile)]
    engine_profile: Option<String>,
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
    pub(super) repeat: usize,
    pub(super) baseline: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) engine_profile: Option<String>,
    pub(super) set_baseline: bool,
    pub(super) quiet: bool,
    pub(super) help: bool,
}

impl BenchOptions {
    pub(super) fn parse(action: &str, args: Vec<String>) -> Result<Self, String> {
        let clap_args = acacia_dev_support::prepare_clap_args(&args, BENCH_VALUE_OPTIONS);
        let parsed = acacia_dev_support::parse_clap::<BenchArgs>(&format!("bench {action}"), &clap_args)
            .map_err(|error| error.to_string())?;
        if !parsed.help {
            let measures = matches!(action, "run" | "record" | "gate");
            if !measures && (parsed.repeat.is_some() || parsed.quiet) {
                return Err(format!("bench {action} does not use run options"));
            }
            if !measures && action != "compare" && parsed.baseline.is_some() {
                return Err(format!("bench {action} does not use --baseline"));
            }
            if !measures && !matches!(action, "build" | "smoke") && parsed.engine_profile.is_some() {
                return Err(format!("bench {action} does not use --engine-profile"));
            }
            if action == "check" && parsed.set.is_some() {
                return Err("unexpected argument to bench check".into());
            }
        }
        let reason = parsed.reason.map(|value| value.trim().to_owned());
        if parsed.set_baseline && action != "compare" {
            return Err("--set-baseline is only valid with bench compare".to_owned());
        }
        let saves = parsed.set_baseline || action == "record";
        if reason.is_some() && !saves {
            return Err("--reason requires --set-baseline or bench record".to_owned());
        }
        if saves && reason.as_deref().is_none_or(str::is_empty) && !parsed.help {
            return Err("saving a baseline requires a nonempty --reason".to_owned());
        }
        if matches!(action, "record" | "gate" | "compare") && parsed.baseline.is_none() && !parsed.help {
            return Err(format!("bench {action} requires --baseline NAME"));
        }
        Ok(Self {
            set: parsed.set.unwrap_or_else(|| "all".to_owned()),
            repeat: parsed.repeat.unwrap_or(DEFAULT_REPEAT),
            baseline: parsed.baseline,
            reason,
            engine_profile: parsed.engine_profile,
            set_baseline: parsed.set_baseline,
            quiet: parsed.quiet,
            help: parsed.help,
        })
    }
}

fn parse_engine_profile(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        Err("--engine-profile requires a non-empty value".to_owned())
    } else {
        Ok(value.to_owned())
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
    let starts_with_alphanumeric = value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric);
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
