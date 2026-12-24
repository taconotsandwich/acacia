//! The catalog as a whole: its tiers, and the mistakes in it that stop a run
//! before any step starts.

use super::*;

const KNOWN_TIERS: &str = concat!(
    "adapter, all, any, any-dev-only-host, basic, blocked, compile, deps, empty, free, ",
    "free-hang, gap, gap-optional, gates, groups, host, jobs, keep, linux, lock, macos, ",
    "net, no-std, probes, rows, signal, slow, stubborn, unlimited, web"
);

#[test]
fn tiers_counts_the_steps_of_each_tier() {
    let output = Catalog::new().run(&["tiers"]);
    assert_exit(&output, 0);
    assert_eq!(
        stdout(&output),
        concat!(
            "adapter 4\nall 2\nany 68\nany-dev-only-host 1\nbasic 2\nblocked 1\ncompile 10\ndeps 3\n",
            "empty 9\nfree 5\nfree-hang 1\ngap 1\ngap-optional 1\ngates 11\ngroups 5\nhost 1\n",
            "jobs 3\nkeep 2\nlinux 1\nlock 4\nmacos 1\nnet 1\nno-std 1\nprobes 4\nrows 2\n",
            "signal 2\nslow 1\nstubborn 2\nunlimited 1\nweb 1\n"
        )
    );
}

#[test]
fn an_unknown_tier_or_an_unmatched_filter_is_a_usage_error() {
    let catalog = Catalog::new();
    let unknown = catalog.run(&["check", "nope"]);
    assert_exit(&unknown, 2);
    assert_eq!(stdout(&unknown), "");
    assert_eq!(
        stderr(&unknown),
        format!("run-steps: unknown tier `nope`; known tiers: {KNOWN_TIERS}\n")
    );
    let several = catalog.run(&["check", "nope", "basic", "zip"]);
    assert_exit(&several, 2);
    assert_eq!(
        stderr(&several),
        format!("run-steps: unknown tiers `nope`, `zip`; known tiers: {KNOWN_TIERS}\n")
    );
    let unmatched = catalog.run(&["plan", "deps", "--only", "nothing"]);
    assert_exit(&unmatched, 2);
    assert_eq!(
        stderr(&unmatched),
        "run-steps: step filters did not match any verifier step in the catalog: `--only=nothing`\n"
    );
}

#[test]
fn catalog_mistakes_are_reported_before_any_step_runs() {
    let dir = tempfile::Builder::new().prefix("run steps ").tempdir().unwrap();
    let justfile = dir.path().join("justfile");
    fs::write(
        &justfile,
        r#"[group("t")]
[metadata("id=untimed", "host=any")]
untimed:

[metadata("id=producer", "timeout=5", "host=any")]
producer:

[group("t")]
[metadata("id=late", "timeout=5", "host=any", "colour=red")]
late: && producer

helper:

[group("t")]
[metadata("id=helped", "timeout=5", "host=any")]
helped: helper

[group("t")]
[metadata("id=shared", "timeout=5", "host=any,moon", "resource=gpu,Lane,gpu")]
shared:

[group("t")]
[metadata("id=lonely", "timeout=5")]
lonely:

[group("t")]
[metadata("rows=family")]
family:
    @echo '{"id": "row", "command": ["true"], "timeout": 5, "tiers": ["t"], "host": ["any"], "after": ["gone"]}'
    @echo '{"id": "producer", "command": ["true"], "timeout": 5, "tiers": ["t"], "host": ["any"]}'
    @echo '{"id": "solo", "command": ["true"], "timeout": 5, "tiers": ["t"]}'

[group("t")]
[metadata("groups=family")]
grouping:
    @echo '{"id": "late", "group": "g", "list": []}'
    @echo '{"id": "row", "group": "", "size": 1}'
    @echo 'oops'
    @echo '{"id": "untimed", "list": ["true"], "folders": ["target/relative"]}'
    @echo '{"id": "lonely"}'
    @echo '{"id": "ghost", "group": "g"}'
    @echo '{"id": "producer", "group": "g", "list": ["true"]}'
    @echo '{"id": "producer", "group": "h"}'
"#,
    )
    .unwrap();
    let output = runner(&justfile, &["check", "t"]).output().unwrap();
    assert_exit(&output, 2);
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        "run-steps: recipe `untimed`: timeout must be a whole number of seconds\n\
         run-steps: recipe `late`: unknown metadata key `colour`\n\
         run-steps: recipe `late`: dependencies after `&&` are not supported\n\
         run-steps: recipe `helped`: dependency `helper` is not a step; a step depends only on \
         steps\n\
         run-steps: recipe `lonely`: host must name where the step runs, `any` if anywhere\n\
         run-steps: rows family `family` line 3: host must name where the step runs, `any` if \
         anywhere\n\
         run-steps: recipe `grouping`: a groups recipe is no step, so it has no tier `t`\n\
         run-steps: groups recipe `grouping` line 1: list must be a non-empty array of strings\n\
         run-steps: groups recipe `grouping` line 2: unknown key `size`\n\
         run-steps: groups recipe `grouping` line 2: group must be a non-empty string\n\
         run-steps: groups recipe `grouping` line 3: not a JSON object\n\
         run-steps: groups recipe `grouping` line 4: a list lists a group's executables\n\
         run-steps: groups recipe `grouping` line 4: folders must be an array of absolute paths\n\
         run-steps: groups recipe `grouping` line 5: names no group or folder\n\
         run-steps: step `shared`: unknown host gate `moon`\n\
         run-steps: step `shared`: resource `Lane` takes lowercase letters, digits and `-`\n\
         run-steps: step `shared`: resource `gpu` is named twice\n\
         run-steps: step `row`: after names unknown step `gone`\n\
         run-steps: step `producer` is declared 2 times\n\
         run-steps: build groups name unknown step `ghost`\n\
         run-steps: step `producer` has 2 build group lines\n"
    );
}
