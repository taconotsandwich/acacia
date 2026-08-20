
use super::*;

type CacheMutation = fn(&mut CacheRepositoryProjection);

fn cache_projection() -> CacheRepositoryProjection {
    CacheRepositoryProjection {
        name: "alpha".to_owned(),
        directory: "alpha-01234567".to_owned(),
        origin: "/reviewed/alpha".to_owned(),
        tag: "v1.0.0".to_owned(),
        tag_commit: "a".repeat(40),
        head_commit: "a".repeat(40),
        bare: true,
        refs: vec![format!("refs/tags/v1.0.0 {}", "a".repeat(40))],
        reachable_objects: vec!["a".repeat(40)],
    }
}

#[test]
fn cache_url_hash_binds_the_full_origin() {
    let alpha = reviewed_cache_url_hash("/registry/alpha");
    let other = reviewed_cache_url_hash("/other/alpha");

    assert_eq!(alpha.len(), 8);
    assert_ne!(alpha, other);
}

#[test]
fn wrong_cache_identity_refs_or_reachable_objects_are_rejected() {
    let reviewed = cache_projection();
    let mutations: [(&str, CacheMutation); 7] = [
        ("origin", |entry| entry.origin.push_str("-wrong")),
        ("tag", |entry| entry.tag.push_str("-wrong")),
        ("tag commit", |entry| entry.tag_commit = "b".repeat(40)),
        ("HEAD commit", |entry| entry.head_commit = "b".repeat(40)),
        ("repository kind", |entry| entry.bare = false),
        ("refs", |entry| {
            entry
                .refs
                .push(format!("refs/tags/v2.0.0 {}", "b".repeat(40)));
        }),
        ("reachable objects", |entry| {
            entry.reachable_objects.push("b".repeat(40));
        }),
    ];
    for (label, mutate) in mutations {
        let mut observed = reviewed.clone();
        mutate(&mut observed);
        assert!(
            require_cache_repositories(&[observed], std::slice::from_ref(&reviewed)).is_err(),
            "wrong cache {label} passed the reviewed cache oracle"
        );
    }
}

#[test]
fn strict_git_integrity_rejects_diagnostics_from_either_output_stream() {
    let repository = Path::new("/reviewed/cache");
    require_clean_git_integrity_output(repository, b"", b"").unwrap();
    for (stdout, stderr) in [
        (&b"unreachable commit a\n"[..], &b""[..]),
        (&b""[..], &b"error: corrupt object\n"[..]),
    ] {
        let error = require_clean_git_integrity_output(repository, stdout, stderr).unwrap_err();
        assert!(
            error.contains("failed strict full Git integrity"),
            "{error}"
        );
    }
}

#[test]
fn cache_directory_collection_stops_at_reviewed_count_plus_one() {
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    let error = read_bounded_cache_entries(root.path(), 2).unwrap_err();
    assert!(error.contains("exact 2-entry reviewed bound"));
}

#[test]
fn extra_cache_projection_is_rejected() {
    let reviewed = cache_projection();
    let mut extra = reviewed.clone();
    extra.name = "extra".to_owned();
    extra.directory = "extra-89abcdef".to_owned();

    assert!(require_cache_repositories(
        &[reviewed.clone(), extra],
        std::slice::from_ref(&reviewed),
    )
    .is_err());
}

#[test]
fn absent_cache_boundary_rejects_even_an_empty_published_directory() {
    let owner = tempfile::tempdir().unwrap();
    let parent = owner.path().join("acacia/packages");
    fs::create_dir_all(&parent).unwrap();
    let cache = parent.join("git");

    require_cache_boundary_absent(owner.path(), &cache).unwrap();
    fs::create_dir(&cache).unwrap();
    let error = require_cache_boundary_absent(owner.path(), &cache).unwrap_err();

    assert!(error.contains("published a Git cache directory"), "{error}");
}
