use std::{collections::BTreeMap, process::Command};

use crate::step_catalog::dump;
use acacia_dev_support::process::{run_captured_command, VERIFIER_HELPER_TIMEOUT};

use super::{just, shell};

#[test]
fn every_direct_recipe_script_is_executable_in_git_index() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let mut command = Command::new("git");
    command
        .current_dir(&root)
        .args(["ls-files", "--stage", "-z"]);
    let output = run_captured_command(&mut command, VERIFIER_HELPER_TIMEOUT).unwrap();
    assert!(output.status.success(), "git ls-files: {:?}", output.status);
    let index = std::str::from_utf8(&output.stdout).unwrap();
    let modes = index
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (metadata, path) = entry.split_once('\t').unwrap();
            (path, metadata.split_whitespace().next().unwrap())
        })
        .collect::<BTreeMap<_, _>>();

    let dump = dump::read(&root).unwrap();
    let mut failures = Vec::new();
    for (name, recipe) in dump.recipes() {
        let (parameters, _) = recipe.parameters();
        let args = parameters
            .iter()
            .map(|parameter| format!("<{dollar}{parameter}>", dollar = '$'))
            .collect::<Vec<_>>();
        let values = parameters.into_iter().zip(args.iter().cloned()).collect();
        let lines = recipe.text(&values);
        let scripts = if recipe.shebang() {
            vec![lines.join("\n")]
        } else {
            just::linewise(&lines)
        };
        let env = recipe
            .env()
            .into_iter()
            .map(|(key, value)| (key, Some(value)))
            .collect();
        for script in scripts {
            let commands = shell::commands(&script, &args, &env)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            for command in commands {
                let Some(program) = command.words.first() else {
                    continue;
                };
                let path = program.strip_prefix("./").unwrap_or(program);
                if let Some(mode) = modes.get(path) {
                    if *mode != "100755" {
                        failures.push(format!(
                            "{name}: {path} has git mode {mode}, expected 100755"
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
