use std::collections::BTreeSet;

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
        let mut set = None;
        let mut allowed_unavailable = BTreeSet::new();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--allow-unavailable" => {
                    index += 1;
                    let capability = args
                        .get(index)
                        .ok_or_else(|| "--allow-unavailable requires a capability".to_string())?;
                    allow_capability(capability, &mut allowed_unavailable)?;
                }
                value if value.starts_with("--allow-unavailable=") => {
                    allow_capability(
                        &value["--allow-unavailable=".len()..],
                        &mut allowed_unavailable,
                    )?;
                }
                "--" => {}
                value if value.starts_with('-') => {
                    return Err(format!("unknown bench option '{value}'"));
                }
                value => {
                    if set.replace(value.to_string()).is_some() {
                        return Err(format!("unexpected bench argument '{value}'"));
                    }
                }
            }
            index += 1;
        }
        Ok(Self {
            set: set.unwrap_or_else(|| "all".to_string()),
            allowed_unavailable,
            help: false,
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

    #[test]
    fn parses_only_explicit_gpu_unavailability() {
        let options = BenchOptions::parse(vec![
            "core".to_string(),
            "--allow-unavailable=gpu".to_string(),
        ])
        .unwrap();
        assert_eq!(options.set, "core");
        assert!(options.allowed_unavailable.contains("gpu"));
        assert!(!options.help);
        assert!(BenchOptions::parse(vec!["--allow-unavailable=cpu".to_string()]).is_err());
    }

    #[test]
    fn help_flags_short_circuit_benchmark_parsing() {
        for flag in ["-h", "--help"] {
            assert!(BenchOptions::parse(vec![flag.to_string()]).unwrap().help);
            assert_eq!(
                parse_single_set(vec![flag.to_string()], "bench-list").unwrap(),
                SetSelection::Help
            );
        }
    }
}
