use super::*;

fn walk_sources(sources: &[(&str, &str)]) -> ModuleTree {
    walk_roots(&["c/src/lib.rs"], sources)
}

fn walk_roots(roots: &[&str], sources: &[(&str, &str)]) -> ModuleTree {
    let sources = sources
        .iter()
        .map(|(path, source)| (PathBuf::from(path), source.to_string()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let roots = roots.iter().map(PathBuf::from).collect::<Vec<_>>();
    walk(&roots, |path| sources.get(path).cloned())
}

fn resolved_paths(tree: &ModuleTree) -> Vec<String> {
    let mut paths = tree
        .wiring
        .iter()
        .map(|wiring| format!("{} -> {}", wiring.file.display(), wiring.resolved.display()))
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

#[test]
fn path_inside_an_inline_module_resolves_below_its_module_directories() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "mod outer { #[path = \"p.rs\"] mod inner; } mod a; mod b; \
             #[path = \"loaded.rs\"] mod loaded;",
        ),
        ("c/src/outer/p.rs", ""),
        ("c/src/a.rs", "mod inline { #[path = \"q.rs\"] mod inner; }"),
        ("c/src/a/inline/q.rs", ""),
        ("c/src/b/mod.rs", "mod inline { #[path = \"r.rs\"] mod inner; }"),
        ("c/src/b/inline/r.rs", ""),
        ("c/src/loaded.rs", "mod inline { #[path = \"s.rs\"] mod inner; }"),
        ("c/src/inline/s.rs", ""),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    assert_eq!(
        resolved_paths(&tree),
        [
            "c/src/a.rs -> c/src/a/inline/q.rs",
            "c/src/b/mod.rs -> c/src/b/inline/r.rs",
            "c/src/lib.rs -> c/src/loaded.rs",
            "c/src/lib.rs -> c/src/outer/p.rs",
            "c/src/loaded.rs -> c/src/inline/s.rs",
        ]
    );
    assert_eq!(tree.reached.len(), 8);
}

#[test]
fn path_on_an_inline_module_names_its_directory() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "#[path = \"d\"] mod m { mod n; #[path = \"x.rs\"] mod x; } mod a; \
             include!(\"inc/part.rs\"); \
             fn f() { #[path = \"t.rs\"] mod t; mod inline { #[path = \"u.rs\"] mod u; } }",
        ),
        ("c/src/d/n.rs", ""),
        ("c/src/d/x.rs", ""),
        (
            "c/src/a.rs",
            "#[path = \"e\"] mod m { mod n; } fn g() { #[path = \"v.rs\"] mod v; }",
        ),
        ("c/src/e/n.rs", ""),
        ("c/src/v.rs", ""),
        ("c/src/inc/part.rs", "mod sub;"),
        ("c/src/inc/sub.rs", ""),
        ("c/src/t.rs", ""),
        ("c/src/inline/u.rs", ""),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    assert_eq!(
        resolved_paths(&tree),
        [
            "c/src/a.rs -> c/src/e",
            "c/src/a.rs -> c/src/v.rs",
            "c/src/lib.rs -> c/src/d",
            "c/src/lib.rs -> c/src/d/x.rs",
            "c/src/lib.rs -> c/src/inc/part.rs",
            "c/src/lib.rs -> c/src/inline/u.rs",
            "c/src/lib.rs -> c/src/t.rs",
        ]
    );
    assert_eq!(tree.reached.len(), 10);
}

#[test]
fn wiring_the_walk_cannot_place_fails_closed() {
    let tree = walk_sources(&[(
        "c/src/lib.rs",
        "#[cfg_attr(test, path = \"x.rs\")] mod a; fn f() { mod b; } mod missing; \
         macro_rules! declare { ($name:ident) => { mod $name; }; } \
         wrapped! { #[path = \"y.rs\"] mod y; } #[path = \"lib.rs\"] mod again; \
         use std::{include as inject, vec}; include!(concat!(\"a\", \".rs\"));",
    )]);
    let errors = tree.errors.iter().cloned().collect::<Vec<_>>().join("\n");
    for expected in [
        "`mod a` takes its path from cfg_attr, which cannot be resolved",
        "`mod b;` inside a block loads no file without #[path]",
        "`mod missing;` resolves to neither of c/src/missing.rs and c/src/missing/mod.rs",
        "macro `macro_rules!` wraps an out-of-line module",
        "macro `wrapped!` wraps a #[path] attribute",
        "c/src/lib.rs loads itself: c/src/lib.rs -> c/src/lib.rs",
        "c/src/lib.rs: renames include!, whose uses cannot be resolved",
        "c/src/lib.rs: include! of a computed path cannot be resolved",
    ] {
        assert!(errors.contains(expected), "{expected} missing from:\n{errors}");
    }
    assert_eq!(tree.errors.len(), 8, "{errors}");
}

#[test]
fn unit_tests_are_recorded_outside_test_only_modules_only() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "#[cfg(test)] mod tests { #[test] fn inner() {} mod deeper { #[test] fn d() {} } } \
             mod plain { #[test] fn bare() {} #[cfg(all(test, unix))] mod unix_tests; } \
             #[cfg(any(test, feature = \"x\"))] mod maybe { #[test] fn m() {} } \
             #[cfg(test)] #[path = \"tests/mod.rs\"] mod wired; \
             #[r#cfg(r#all(r#test, unix))] mod raw_tests { #[r#test] fn r() {} } \
             #[cfg(test)] mod flat; \
             cases! { #[test] fn generated() {} } \
             macro_rules! make { () => { #[cfg(all(test, unix))] mod made {} }; } \
             quote! { #[cfg(any(feature = \"authoring\", test))] fn f() {} } \
             #[cfg(test)] mod hidden { cases! { #[test] fn h() {} } }",
        ),
        ("c/src/plain/unix_tests.rs", "#[test] fn hidden() {}"),
        ("c/src/tests/mod.rs", "#[test] fn wired() {} include!(\"more.rs\");"),
        ("c/src/tests/more.rs", "#[tokio::test] async fn more() {}"),
        ("c/src/flat.rs", "#[test] fn flat() {}"),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    let sites = tree
        .tests
        .iter()
        .map(|site| format!("{} {} {:?}", site.file.display(), site.path, site.kind))
        .collect::<Vec<_>>();
    assert_eq!(
        sites,
        [
            "c/src/lib.rs cases! Macro",
            "c/src/lib.rs flat FileModule(\"c/src/flat.rs\")",
            "c/src/lib.rs hidden InlineModule",
            "c/src/lib.rs macro_rules! Macro",
            "c/src/lib.rs maybe::m Function",
            "c/src/lib.rs plain::bare Function",
            "c/src/lib.rs plain::unix_tests FileModule(\"c/src/plain/unix_tests.rs\")",
            "c/src/lib.rs raw_tests InlineModule",
            "c/src/lib.rs tests InlineModule",
            "c/src/lib.rs wired FileModule(\"c/src/tests/mod.rs\")",
        ]
    );
    assert_eq!(tree.reached.len(), 5);
}

#[test]
fn each_root_places_a_file_at_the_module_path_it_reaches_it_by() {
    let tree = walk_roots(
        &["c/src/lib.rs", "c/src/main.rs"],
        &[
            (
                "c/src/lib.rs",
                "mod a; #[path = \"a.rs\"] mod again; mod inline { include!(\"inc.rs\"); }",
            ),
            // `mod a;` makes a.rs a non-mod-rs file and `#[path]` a mod-rs
            // one, so its `mod b;` loads a different file through each.
            ("c/src/a.rs", "mod b;"),
            ("c/src/a/b.rs", ""),
            ("c/src/b.rs", ""),
            ("c/src/inc.rs", ""),
            ("c/src/main.rs", "#[path = \"a.rs\"] mod shared;"),
        ],
    );
    assert_eq!(tree.errors, BTreeSet::new());
    let mut placements = tree
        .placements
        .iter()
        .map(|placement| {
            format!(
                "{} {} {}",
                placement.file.display(),
                placement.root.display(),
                placement.module.join("::")
            )
        })
        .collect::<Vec<_>>();
    placements.sort();
    assert_eq!(
        placements,
        [
            "c/src/a.rs c/src/lib.rs a",
            "c/src/a.rs c/src/lib.rs again",
            "c/src/a.rs c/src/main.rs shared",
            "c/src/a/b.rs c/src/lib.rs a::b",
            "c/src/b.rs c/src/lib.rs again::b",
            "c/src/b.rs c/src/main.rs shared::b",
            "c/src/inc.rs c/src/lib.rs inline",
            "c/src/lib.rs c/src/lib.rs ",
            "c/src/main.rs c/src/main.rs ",
        ]
    );
}

#[test]
fn a_placement_records_whether_only_test_builds_compile_it() {
    let tree = walk_sources(&[
        (
            "c/src/lib.rs",
            "mod shipped; #[cfg(test)] mod tests; #[cfg(any(test, feature = \"x\"))] mod either; \
             #[cfg(test)] mod inline { mod nested; include!(\"inc.rs\"); }",
        ),
        ("c/src/shipped.rs", ""),
        ("c/src/tests.rs", "mod deeper;"),
        ("c/src/tests/deeper.rs", ""),
        ("c/src/either.rs", ""),
        ("c/src/inline/nested.rs", ""),
        ("c/src/inc.rs", ""),
    ]);
    assert_eq!(tree.errors, BTreeSet::new());
    let placements = tree
        .placements
        .iter()
        .map(|placement| (placement.file.display().to_string(), placement.test_only))
        .collect::<Vec<_>>();
    assert_eq!(
        placements,
        [
            ("c/src/either.rs".to_owned(), false),
            ("c/src/inc.rs".to_owned(), true),
            ("c/src/inline/nested.rs".to_owned(), true),
            ("c/src/lib.rs".to_owned(), false),
            ("c/src/shipped.rs".to_owned(), false),
            ("c/src/tests/deeper.rs".to_owned(), true),
            ("c/src/tests.rs".to_owned(), true),
        ]
    );
}

#[test]
fn parallel_roots_match_the_serial_walk_including_errors() {
    let roots = ["c/src/lib.rs", "c/src/main.rs", "c/src/broken.rs", "c/src/missing.rs"].map(PathBuf::from);
    let sources = [
        ("c/src/lib.rs", "#[path = \"shared.rs\"] mod shared;"),
        ("c/src/main.rs", "#[cfg(test)] #[path = \"shared.rs\"] mod shared;"),
        ("c/src/shared.rs", "#[test] fn shared() {} include!(\"shared.rs\");"),
        ("c/src/broken.rs", "fn {"),
    ]
    .into_iter()
    .map(|(path, source)| (PathBuf::from(path), source))
    .collect::<std::collections::BTreeMap<_, _>>();
    let read = |path: &Path| sources.get(path).map(|source| source.to_string());
    let serial = walk_serial(&roots, read);
    let parallel = walk(&roots, read);
    assert_eq!(parallel.wiring, serial.wiring);
    assert_eq!(parallel.tests, serial.tests);
    assert_eq!(parallel.reached, serial.reached);
    assert_eq!(parallel.placements, serial.placements);
    assert_eq!(parallel.errors, serial.errors);
}
