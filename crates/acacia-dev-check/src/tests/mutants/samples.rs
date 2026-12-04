use super::*;

fn sample(package: &str, shards: u64) -> Sample {
    Sample {
        package: package.to_string(),
        shards,
    }
}

#[test]
fn rows_skip_comments_and_keep_a_package_and_its_shard_count() {
    assert_eq!(
        parse("# package\tshards\n\nalpha\t14\nbeta\t1\n").unwrap(),
        [sample("alpha", 14), sample("beta", 1)]
    );
}

#[test]
fn malformed_rows_name_their_line_and_fault() {
    for (text, fault) in [
        ("alpha\n", "line 1: expected a package and a shard count"),
        ("alpha\t4\t76\n", "line 1: expected a package and a shard count"),
        ("\t4\n", "line 1: the package is empty"),
        (" alpha\t4\n", "line 1: the package is empty or has spaces"),
        ("alpha\t0\n", "line 1: `0` is not a positive shard count"),
        ("alpha\t-4\n", "line 1: `-4` is not a positive shard count"),
        ("alpha\t04\n", "line 1: `04` is not a positive shard count"),
        ("alpha\t4%\n", "line 1: `4%` is not a positive shard count"),
        ("beta\t4\nalpha\t4\n", "line 2: rows are sorted"),
        ("alpha\t4\nalpha\t8\n", "line 2: rows are sorted"),
    ] {
        let error = parse(text).unwrap_err();
        assert!(error.contains(fault), "{text:?}: expected {fault:?} in {error:?}");
    }
}

#[test]
fn a_package_runs_its_sample_unless_a_shard_is_asked_for() {
    let samples = [sample("alpha", 14)];
    let members = ["alpha".to_string(), "beta".to_string()];
    assert_eq!(
        shard(&samples, &members, "alpha", None).unwrap().as_deref(),
        Some("0/14")
    );
    assert_eq!(
        shard(&samples, &members, "alpha", Some("3/14")).unwrap().as_deref(),
        Some("3/14")
    );
    assert_eq!(shard(&samples, &members, "beta", None).unwrap(), None);
    assert_eq!(
        shard(&samples, &members, "beta", Some("1/2")).unwrap().as_deref(),
        Some("1/2")
    );
}

#[test]
fn a_row_for_no_workspace_package_fails_every_package_run() {
    let samples = [sample("alpha", 14), sample("gone", 3)];
    let error = shard(&samples, &["alpha".to_string()], "alpha", Some("0/2")).unwrap_err();
    assert!(error.contains("names packages the workspace does not have"), "{error}");
    assert!(error.contains("  gone"), "{error}");
    assert!(!error.contains("alpha"), "{error}");
}
