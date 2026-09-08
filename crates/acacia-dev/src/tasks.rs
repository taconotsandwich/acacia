use crate::{bench, verify};

pub(crate) fn check(mut args: Vec<String>) -> Result<(), String> {
    trim_separator(&mut args);
    let Some(command) = args.first().cloned() else {
        return verify::check(args);
    };
    let run: fn(Vec<String>) -> Result<(), String> = match command.as_str() {
        "actions" => crate::actions,
        "tiers" => |args| {
            simple(
                "check tiers",
                "List check tiers and step counts.",
                args,
                || verify::tiers(Vec::new()),
            )
        },
        "bindgen" => |args| {
            simple(
                "check bindgen",
                "Check generated bindings for drift.",
                args,
                crate::check_bindgen,
            )
        },
        "complexity" => crate::complexity::complexity,
        "deny" => crate::deny::deny,
        "k8s" => |args| {
            simple(
                "check k8s",
                "Check Kubernetes lifecycle on a Linux x86_64 host.",
                args,
                || {
                    let root = crate::workspace_root()?;
                    crate::run_status(&root, "containers/kubernetes/conformance", &[])
                },
            )
        },
        "line-cap" => crate::line_cap::line_cap,
        "machete" => crate::machete::machete,
        "nativeaot" => crate::nativeaot_link::nativeaot_link,
        "toolchain" => crate::toolchain::check,
        "warnings" => crate::warnings::warnings,
        _ => return verify::check(args),
    };
    args.remove(0);
    if let Some(description) = gate_description(&command) {
        simple(&format!("check {command}"), description, args, || {
            run(Vec::new())
        })
    } else {
        run(args)
    }
}

fn gate_description(command: &str) -> Option<&'static str> {
    match command {
        "complexity" => Some("Check function complexity against the workspace ceiling."),
        "line-cap" => Some("Check the 640-line source limit and recorded exceptions."),
        "machete" => Some("Check for unused Cargo dependencies."),
        "nativeaot" => Some("Compile and link the managed engine through NativeAOT."),
        "toolchain" => Some("Verify active Rust and .NET toolchains match repository pins."),
        "warnings" => Some("Run the workspace Clippy warnings gate."),
        _ => None,
    }
}

pub(crate) fn bench(mut args: Vec<String>) -> Result<(), String> {
    trim_separator(&mut args);
    match args.first().map(String::as_str) {
        Some("list") => {
            args.remove(0);
            bench::list(args)
        }
        Some("check") => {
            args.remove(0);
            simple(
                "bench check",
                "Validate the benchmark registry without running benchmarks.",
                args,
                || bench::check(Vec::new()),
            )
        }
        _ => bench::bench(args),
    }
}

pub(crate) fn packages(mut args: Vec<String>) -> Result<(), String> {
    trim_separator(&mut args);
    match args.first().map(String::as_str) {
        Some("builds") => {
            args.remove(0);
            crate::profile_builds::run(args)
        }
        Some("managed") => {
            args.remove(0);
            crate::managed_profiles::run(args)
        }
        Some("sync") => {
            args.remove(0);
            crate::engine_package_sync(args)
        }
        Some("plan") => {
            args.remove(0);
            crate::editor_build_plan(args)
        }
        _ => crate::engine_package_report(args),
    }
}

fn trim_separator(args: &mut Vec<String>) {
    while args.first().is_some_and(|arg| arg == "--") {
        args.remove(0);
    }
}

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct HelpOptions {
    #[arg(long)]
    help: bool,
}

fn simple(
    command: &str,
    description: &str,
    args: Vec<String>,
    run: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let args = acacia_dev_bundle::prepare_clap_args(&args, &[]);
    let options: HelpOptions = acacia_dev_bundle::parse_clap(command, &args)?;
    if options.help {
        println!("Usage: just {command}\n\n{description}\n\n  -h, --help  Show this help");
        Ok(())
    } else {
        run()
    }
}
