use std::os::unix::fs::PermissionsExt;

use super::*;

fn executable(path: &Path, source: &str) {
    fs::write(path, source).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn generators_catalog() -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("setup")]
[metadata("rows=first")]
first:
    @sh generator.sh first

[metadata("groups=fixture")]
groups:
    @sh generator.sh groups

[group("setup")]
[metadata("rows=second")]
second:
    @sh generator.sh second
"#,
    )
    .unwrap();
    fs::write(
        catalog.root().join("generator.sh"),
        r#"name=$1
: > "$RUN_STEPS_STATE/$name.started"
if [ "${SETUP_WAIT-}" = "$name" ]; then
    sleep 30 &
    printf '%s\n' "$!" > "$RUN_STEPS_STATE/child.pid"
    printf '%s\n' "$CARGO_MAKEFLAGS" > "$RUN_STEPS_STATE/flags"
    wait
fi
tries=0
for other in first groups second; do
    while [ ! -f "$RUN_STEPS_STATE/$other.started" ]; do
        tries=$((tries + 1))
        [ "$tries" -lt 100 ] || exit 3
        sleep 0.05
    done
done
[ "${SETUP_FAIL-}" != "$name" ] || exit 3
if [ "$name" = first ]; then sleep 0.2; fi
: > "$RUN_STEPS_STATE/$name.finished"
if [ "$name" = groups ]; then
    printf '%s\n' '{"id":"setup.first","group":"fixture"}'
else
    printf '{"id":"setup.%s","command":["true"],"timeout":30,"tiers":["setup"],"host":["any"]}\n' "$name"
fi
"#,
    )
    .unwrap();
    catalog
}

#[test]
fn generators_start_together_and_keep_the_original_catalog_order() {
    let catalog = generators_catalog();
    let output = catalog.run(&["plan", "setup", "--json"]);
    assert_exit(&output, 0);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let steps = plan["steps"].as_array().unwrap();
    assert_eq!(steps[0]["id"], "setup.first");
    assert_eq!(steps[1]["id"], "setup.second");
    assert_eq!(steps[0]["group"], "fixture");
}

#[test]
fn a_failed_generator_is_named_after_every_generator_has_finished() {
    let catalog = generators_catalog();
    let output = catalog
        .command(&["plan", "setup"])
        .env("SETUP_FAIL", "first")
        .output()
        .unwrap();
    assert_exit(&output, 2);
    assert!(stderr(&output).contains("run-steps: recipe `first` failed"));
    for name in ["groups.finished", "second.finished"] {
        assert!(catalog.state(name).is_some(), "{name}");
    }
}

fn feature_catalog() -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("setup")]
[metadata("rows=fixture")]
rows:
    @printf '%s\n' "$CARGO_MAKEFLAGS" > "$RUN_STEPS_STATE/generator-flags"
    @cat rows.jsonl
"#,
    )
    .unwrap();
    let feature = |id| {
        json!({
            "id": id,
            "command": ["cargo", "run", "-p", "acacia-dev-check", "--locked", "--", "feature-check",
                "cargo", "hack", "check", "two words", "a'b"],
            "timeout": 30, "tiers": ["setup"], "host": ["any"]
        })
    };
    let replace = json!({
        "id": "setup.replace",
        "command": ["sh", "-ec", "printf '#!/bin/sh\\nexit 91\\n' > \"$DEV_CHECK_ARTIFACT\""],
        "timeout": 30, "tiers": ["setup"], "host": ["any"]
    });
    fs::write(
        catalog.root().join("rows.jsonl"),
        [feature("setup.first"), replace, feature("setup.second")]
            .map(|row| row.to_string())
            .join("\n"),
    )
    .unwrap();
    let bin = catalog.root().join("bin");
    fs::create_dir(&bin).unwrap();
    executable(
        &bin.join("cargo"),
        r#"#!/bin/sh
printf '%s\n' "$*" >> "$RUN_STEPS_STATE/cargo.calls"
[ "$*" = 'build --locked -p acacia-dev-check --bin acacia-dev-check --message-format=json' ] || exit 81
printf '%s\n' "$CARGO_MAKEFLAGS" > "$RUN_STEPS_STATE/prebuild-flags"
printf '%s\n%s\n' "$CARGO_TARGET_DIR" "$CARGO_BUILD_TARGET" > "$RUN_STEPS_STATE/prebuild-env"
case "${PREBUILD_MODE-}" in
    fail) exit 3 ;;
    missing) printf '%s\n' '{"reason":"build-finished","success":true}'; exit ;;
    wait)
        sleep 30 &
        printf '%s\n' "$!" > "$RUN_STEPS_STATE/child.pid"
        printf '%s\n' "$CARGO_MAKEFLAGS" > "$RUN_STEPS_STATE/flags"
        wait
        ;;
esac
jq -cn --arg executable "$DEV_CHECK_ARTIFACT" '{reason:"compiler-artifact",target:{name:"acacia-dev-check",kind:["bin"]},executable:$executable}'
"#,
    );
    let artifact = catalog
        .root()
        .join("artifacts with spaces/fixture-target/debug/acacia-dev-check");
    fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    executable(
        &artifact,
        r#"#!/bin/sh
if [ "$1" = check ]; then printf '[]\n'; exit; fi
printf '%s\n' "$0" >> "$RUN_STEPS_STATE/bin-paths"
printf '%s\n' "$CARGO_MAKEFLAGS" >> "$RUN_STEPS_STATE/step-flags"
printf '%s\n' "$@" >> "$RUN_STEPS_STATE/args"
if [ "${FEATURE_WAIT-}" = 1 ]; then
    sleep 30 &
    printf '%s\n' "$!" > "$RUN_STEPS_STATE/child.pid"
    printf '%s\n' "$CARGO_MAKEFLAGS" > "$RUN_STEPS_STATE/flags"
    wait
fi
"#,
    );
    catalog
}

fn setup_command(catalog: &Catalog, args: &[&str]) -> Command {
    let mut command = catalog.command(args);
    command
        .env_remove("CARGO_MAKEFLAGS")
        .env_remove("MAKEFLAGS");
    command
}

fn feature_command(catalog: &Catalog, args: &[&str]) -> Command {
    let root = catalog.root();
    let mut command = setup_command(catalog, args);
    command
        .env(
            "PATH",
            format!(
                "{}:{}",
                root.join("bin").display(),
                std::env::var("PATH").unwrap()
            ),
        )
        .env("CARGO_TARGET_DIR", root.join("artifacts with spaces"))
        .env("CARGO_BUILD_TARGET", "fixture-target")
        .env("CARGO_BUILD_JOBS", "3")
        .env(
            "DEV_CHECK_ARTIFACT",
            root.join("artifacts with spaces/fixture-target/debug/acacia-dev-check"),
        );
    command
}

fn fifo(flags: &str) -> &Path {
    Path::new(
        flags
            .trim_end()
            .strip_prefix("-j --jobserver-auth=fifo:")
            .unwrap(),
    )
}

#[test]
fn feature_rows_reuse_one_private_binary_and_the_run_s_jobserver() {
    let catalog = feature_catalog();
    let output = feature_command(&catalog, &["check", "setup"])
        .output()
        .unwrap();
    assert_exit(&output, 0);
    assert_eq!(
        ran(&output),
        ["setup.first", "setup.replace", "setup.second"]
    );
    assert_eq!(catalog.state("cargo.calls").unwrap().lines().count(), 1);
    let paths = catalog.state("bin-paths").unwrap();
    let paths = paths.lines().collect::<Vec<_>>();
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[0], paths[1]);
    assert!(!paths[0].contains("artifacts with spaces"));
    assert!(!Path::new(paths[0]).exists());
    let flags = catalog.state("generator-flags").unwrap();
    assert_eq!(catalog.state("prebuild-flags").unwrap(), flags);
    assert_eq!(catalog.state("step-flags").unwrap(), flags.repeat(2));
    assert!(!fifo(&flags).exists());
    assert_eq!(
        catalog.state("prebuild-env").unwrap(),
        format!(
            "{}/artifacts with spaces\nfixture-target\n",
            catalog.root().display()
        )
    );
    assert_eq!(
        catalog.state("args").unwrap(),
        "feature-check\ncargo\nhack\ncheck\ntwo words\na'b\n".repeat(2)
    );
}

#[test]
fn only_plan_and_tiers_do_not_prebuild() {
    for args in [&["plan", "setup", "--json"][..], &["tiers"]] {
        let catalog = feature_catalog();
        let output = feature_command(&catalog, args)
            .env("CARGO_MAKEFLAGS", "inherited")
            .output()
            .unwrap();
        assert_exit(&output, 0);
        assert!(catalog.state("cargo.calls").is_none());
        if args[0] != "check" {
            assert_eq!(catalog.state("generator-flags").unwrap(), "inherited\n");
        }
        if args[0] == "plan" {
            let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(plan["steps"][0]["command"][0], "cargo");
            assert_eq!(plan["steps"][0]["command"][1], "run");
        }
    }
}

#[test]
fn prebuild_failure_or_missing_artifacts_stop_before_the_scheduler() {
    for (mode, error) in [
        ("fail", "cannot build acacia-dev-check"),
        ("missing", "cannot read the acacia-dev-check executable"),
    ] {
        let catalog = feature_catalog();
        let output = feature_command(&catalog, &["check", "setup"])
            .env("PREBUILD_MODE", mode)
            .output()
            .unwrap();
        assert_exit(&output, 2);
        assert!(stderr(&output).contains(error));
        assert!(catalog.state("bin-paths").is_none());
        assert!(!fifo(&catalog.state("prebuild-flags").unwrap()).exists());
    }
}

#[test]
fn independent_runs_reuse_an_inherited_jobserver_without_owning_its_fifo() {
    for variable in ["CARGO_MAKEFLAGS", "MAKEFLAGS"] {
        let owner = tempfile::tempdir().unwrap();
        let path = owner.path().join("jobserver");
        assert!(
            Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let _owner = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let flags = format!("-j --jobserver-auth=fifo:{}", path.display());
        let catalogs = [feature_catalog(), feature_catalog(), feature_catalog()];
        let children = catalogs
            .iter()
            .map(|catalog| {
                feature_command(catalog, &["check", "setup"])
                    .env(variable, &flags)
                    .spawn()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        for (catalog, child) in catalogs.iter().zip(children) {
            assert_exit(&child.wait_with_output().unwrap(), 0);
            for name in ["generator-flags", "prebuild-flags"] {
                assert_eq!(catalog.state(name).unwrap(), format!("{flags}\n"));
            }
            assert_eq!(
                catalog.state("step-flags").unwrap(),
                format!("{flags}\n").repeat(2)
            );
        }
        assert!(path.exists(), "a borrower removed the outer jobserver");
    }
}

#[test]
fn jobserver_seeds_total_minus_one_tokens_and_preserves_cargo_build_jobs() {
    for jobs in [
        None,
        Some("0"),
        Some("-2"),
        Some("invalid"),
        Some("1"),
        Some("+1"),
        Some("03"),
    ] {
        let catalog = feature_catalog();
        executable(
            &catalog.root().join("bin/getconf"),
            "#!/bin/sh\nprintf '3\\n'\n",
        );
        fs::write(
            catalog.root().join("rows.jsonl"),
            json!({
                "id": "setup.tokens", "timeout": 30, "tiers": ["setup"], "host": ["any"],
                "command": ["bash", "-ec", concat!(
                    "fifo=${CARGO_MAKEFLAGS#-j --jobserver-auth=fifo:}\n",
                    "test -p \"$fifo\"\nexec 8<>\"$fifo\"\ncount=0\n",
                    "while IFS= read -r -n 1 -t 1 -u 8 token; do count=$((count + 1)); done\n",
                    "printf '%s\\n%s\\n' \"$count\" \"${CARGO_BUILD_JOBS-unset}\" > \"$RUN_STEPS_STATE/tokens\""
                )]
            }).to_string(),
        ).unwrap();
        let mut command = feature_command(&catalog, &["check", "setup"]);
        if let Some(jobs) = jobs {
            command.env("CARGO_BUILD_JOBS", jobs);
        } else {
            command.env_remove("CARGO_BUILD_JOBS");
        }
        let output = command.output().unwrap();
        assert_exit(&output, 0);
        let tokens = if matches!(jobs, Some("1" | "+1")) {
            0
        } else {
            2
        };
        assert_eq!(
            catalog.state("tokens").unwrap(),
            format!("{tokens}\n{}\n", jobs.unwrap_or("unset"))
        );
    }
}

#[test]
fn interrupts_stop_children_and_remove_the_fifo_and_private_binary() {
    for stage in ["generator", "prebuild", "step"] {
        let catalog = if stage != "generator" {
            feature_catalog()
        } else {
            generators_catalog()
        };
        let mut command = if stage != "generator" {
            feature_command(&catalog, &["check", "setup"])
        } else {
            setup_command(&catalog, &["check", "setup"])
        };
        command
            .env(
                "SETUP_WAIT",
                if stage == "generator" { "first" } else { "" },
            )
            .env(
                "PREBUILD_MODE",
                if stage == "prebuild" { "wait" } else { "" },
            )
            .env("FEATURE_WAIT", if stage == "step" { "1" } else { "" });
        let child = command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while catalog.state("flags").is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
        terminate(child.id());
        let output = child.wait_with_output().unwrap();
        assert_exit(&output, 143);
        let pid = catalog.state("child.pid").unwrap();
        assert!(!alive(pid.trim()), "{pid} outlived setup");
        assert!(!fifo(&catalog.state("flags").unwrap()).exists());
        if stage == "step" {
            let binary = catalog.state("bin-paths").unwrap();
            assert!(!Path::new(binary.trim_end()).exists());
        }
    }
}
