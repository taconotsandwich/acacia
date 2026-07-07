use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

const HELP: &str = "\
Usage:
  acacia-editor launcher [args]
  acacia-editor editor [project-path]

Commands:
  launcher    Open the Acacia project launcher.
  editor      Open the Acacia editor shell.

The launcher and editor commands dispatch to the bundled GUI binaries next to
this executable. PROJECT_PATH may also be supplied through ACACIA_EDITOR_PROJECT.
";

const LAUNCHER_HELP: &str = "\
Usage:
  acacia-editor launcher

Open the Acacia project launcher.
";

const EDITOR_HELP: &str = "\
Usage:
  acacia-editor editor [project-path]

Open the Acacia editor shell. If PROJECT_PATH is omitted, the editor reads
ACACIA_EDITOR_PROJECT, then falls back to its packaged default.
";

fn main() {
    std::process::exit(run(std::env::args_os()));
}

fn run(args: impl IntoIterator<Item = OsString>) -> i32 {
    let mut args = args.into_iter();
    let _program = args.next();
    let Some(command) = args.next() else {
        print!("{HELP}");
        return 0;
    };
    if is_help(&command) {
        print!("{HELP}");
        return 0;
    }

    let rest = args.collect::<Vec<_>>();
    match command.to_string_lossy().as_ref() {
        "launcher" => {
            if rest.iter().any(|arg| is_help(arg)) {
                print!("{LAUNCHER_HELP}");
                0
            } else {
                run_sibling("acacia-launcher", &rest)
            }
        }
        "editor" | "shell" => {
            if rest.iter().any(|arg| is_help(arg)) {
                print!("{EDITOR_HELP}");
                0
            } else {
                run_sibling("acacia-editor-shell", &rest)
            }
        }
        other => {
            eprintln!("acacia-editor: unknown command '{other}'");
            eprintln!();
            eprint!("{HELP}");
            2
        }
    }
}

fn run_sibling(binary: &str, args: &[OsString]) -> i32 {
    let executable = resolve_sibling(binary).unwrap_or_else(|| PathBuf::from(binary));
    match Command::new(&executable).args(args).status() {
        Ok(status) => status_code(status),
        Err(err) => {
            eprintln!(
                "acacia-editor: failed to run {}: {err}",
                executable.display()
            );
            1
        }
    }
}

fn resolve_sibling(binary: &str) -> Option<PathBuf> {
    let mut name = binary.to_string();
    name.push_str(std::env::consts::EXE_SUFFIX);
    let path = std::env::current_exe().ok()?.parent()?.join(name);
    path.is_file().then_some(path)
}

fn status_code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| if status.success() { 0 } else { 1 })
}

fn is_help(arg: &OsStr) -> bool {
    matches!(arg.to_str(), Some("--help" | "-h"))
}
