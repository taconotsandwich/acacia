use super::*;

fn listed(root: &Repository, exclusions: &[String]) -> Vec<serde_json::Value> {
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(root.path())
        .env("TMPDIR", root.temporary())
        .env("TEMP", root.temporary())
        .env("TMP", root.temporary())
        .args(["mutants", "--config", "mutants.toml", "--list", "--json"]);
    for path in exclusions {
        command.args(["--exclude", path]);
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn a_parent_path_module_is_excluded_only_when_the_build_never_compiles_it() {
    for compiled in [false, true] {
        let root = repository();
        for directory in ["a", "x"] {
            fs::create_dir(root.path().join(directory)).unwrap();
        }
        fs::write(root.path().join("source file.rs"), "mod a;\n").unwrap();
        let cfg = if compiled { "" } else { "#[cfg(any())]\n" };
        fs::write(
            root.path().join("a/mod.rs"),
            format!("{cfg}#[path = \"../x/y.rs\"] pub mod child;\n"),
        )
        .unwrap();
        fs::write(root.path().join("x/y.rs"), "pub fn value() -> bool { true }\n").unwrap();
        git(root.path(), &["add", "."]);
        let mutants = listed(&root, &[]);
        let alias = "a/../x/y.rs";
        assert!(mutants.iter().any(|mutant| mutant["file"] == alias), "{mutants:?}");
        fs::write(root.path().join("listed.json"), serde_json::to_vec(&mutants).unwrap()).unwrap();
        let output = fake_cargo_run(&root, &["sweep"]);
        assert_failed_with("recorded parent path scope", &output, "cargo mutants failed");
        let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
        let excluded: Vec<String> = args
            .lines()
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|pair| pair[0] == "--exclude")
            .map(|pair| pair[1].to_string())
            .collect();
        let expected = if compiled {
            vec!["unused.rs"]
        } else {
            vec![alias, "unused.rs", "x/y.rs"]
        };
        assert_eq!(excluded, expected);
        let remaining = listed(&root, &excluded);
        assert_eq!(
            remaining.iter().any(|mutant| mutant["file"] == alias),
            compiled,
            "{remaining:?}"
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.contains(&format!("==> Not compiled on this host, left out: {alias}\n")),
            !compiled
        );
    }
}

#[test]
fn an_included_production_source_stops_the_run_until_the_unlisted_file_names_it() {
    for named in [false, true] {
        let root = repository();
        fs::write(root.path().join("source file.rs"), "include!(\"included.rs\");\n").unwrap();
        fs::write(root.path().join("included.rs"), "pub fn included() -> bool { true }\n").unwrap();
        if named {
            fs::write(
                root.path().join(UNLISTED),
                "mutation-diff-fixture\tincluded.rs\tincluded\n",
            )
            .unwrap();
        }
        git(root.path(), &["add", "."]);
        let output = fake_cargo_run(&root, &["sweep"]);
        if named {
            assert_failed_with("named include", &output, "cargo mutants failed");
            assert!(root.path().join("mutants-args").is_file());
        } else {
            assert_failed_with("unnamed include", &output, "cargo-mutants never lists");
            assert_failed_with("unnamed include", &output, "\n  included.rs");
            assert!(!root.path().join("mutants-args").exists());
        }
    }
}
