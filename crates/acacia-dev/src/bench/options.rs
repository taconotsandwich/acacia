use std::collections::BTreeSet;

const BENCH_VALUE_OPTIONS: &[&str] = &["--allow-unavailable"];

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
    #[arg(long)]
    help: bool,
    #[arg(value_name = "SET")]
    sets: Vec<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BenchOptions {
    pub(super) set: String,
    pub(super) allowed_unavailable: BTreeSet<String>,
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
                help: true,
            });
        }
        let clap_args = acacia_dev_bundle::prepare_clap_args(&args, BENCH_VALUE_OPTIONS);
        let parsed = acacia_dev_bundle::parse_clap::<BenchArgs>("bench", &clap_args)?;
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
            help: parsed.help,
        })
    }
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
mod tests {
    use super::*;

    fn strings<const N: usize>(args: [&str; N]) -> Vec<String> {
        args.into_iter().map(str::to_string).collect()
    }

    #[test]
    fn parses_set_and_unavailability_constraints() {
        let options = BenchOptions::parse(strings([
            "--",
            "core",
            "--",
            "--allow-unavailable=gpu",
        ]))
        .unwrap();
        assert_eq!(options.set, "core");
        assert!(options.allowed_unavailable.contains("gpu"));
        assert!(!options.help);
        assert_eq!(
            BenchOptions::parse(strings(["--allow-unavailable=cpu"])).unwrap_err(),
            "unknown unavailable capability 'cpu'; expected gpu"
        );
        assert_eq!(
            BenchOptions::parse(strings([
                "--allow-unavailable",
                "gpu",
                "--allow-unavailable=gpu",
            ]))
            .unwrap_err(),
            "duplicate --allow-unavailable gpu"
        );
        assert_eq!(
            BenchOptions::parse(strings(["core", "network"])).unwrap_err(),
            "unexpected bench argument 'network'"
        );
    }

    #[test]
    fn help_flags_short_circuit_benchmark_parsing() {
        for flag in ["-h", "--help"] {
            let options = BenchOptions::parse(strings(["--bogus", flag]))
                .expect("help must short-circuit invalid arguments");
            assert!(options.help);
            assert_eq!(
                parse_single_set(strings([flag]), "bench-list").unwrap(),
                SetSelection::Help
            );
        }
    }
}
