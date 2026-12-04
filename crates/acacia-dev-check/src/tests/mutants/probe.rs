use super::*;

#[test]
fn a_probe_goes_where_each_function_item_starts_and_probes_share_a_place() {
    let source = "/// Kept.\n#[inline]\npub fn kept() {}\nimpl S {\n    fn a() {} fn b() {}\n}\n";
    assert_eq!(
        place(source, &[(5, 15, 3), (3, 1, 2), (5, 5, 1), (3, 1, 0)]).unwrap(),
        "/// Kept.\n#[inline]\n#[acacia_mutation_probe_0] #[acacia_mutation_probe_2] pub fn kept() {}\nimpl S {\n    \
         #[acacia_mutation_probe_1] fn a() {} #[acacia_mutation_probe_3] fn b() {}\n}\n"
    );
    // Columns count characters, not bytes.
    assert_eq!(
        place("/* é */ fn f() {}\r\n", &[(1, 9, 0)]).unwrap(),
        "/* é */ #[acacia_mutation_probe_0] fn f() {}\r\n"
    );
}

#[test]
fn a_probe_refuses_a_place_where_no_function_starts() {
    let source = "/// Kept.\npub fn kept() {}\nfnord();\n";
    for (probe, fault) in [
        ((2, 2, 0), "2:2 does not start a function: `ub fn kept() {}`"),
        ((3, 1, 0), "3:1 does not start a function: `fnord();`"),
        ((2, 40, 0), "2:40 is past the end of its line"),
        ((9, 1, 0), "line 9 is past the end of the file"),
        ((0, 1, 0), "line 0 is past the end of the file"),
    ] {
        assert_eq!(place(source, &[probe]).unwrap_err(), fault, "{probe:?}");
    }
}

#[test]
fn probe_ids_are_read_from_each_name_a_message_holds() {
    assert_eq!(
        probe_ids("cannot find attribute `acacia_mutation_probe_12` in this scope"),
        [12]
    );
    assert_eq!(
        probe_ids("acacia_mutation_probe_1 and acacia_mutation_probe_20"),
        [1, 20]
    );
    assert!(probe_ids("mismatched types").is_empty());
    assert!(probe_ids("acacia_mutation_probe_ alone").is_empty());
}

const LIBRARY: &str = "pub fn kept(a: u32) -> u32 {\n    a + 1\n}\n\n#[cfg(any())]\npub fn gone(a: u32) -> u32 {\n    \
                       a + 2\n}\n\n#[cfg(test)]\nfn only_in_tests() -> u32 {\n    3\n}\n";

/// A one-package workspace of `files`, and a command in it whose directory
/// and environment the probe build takes.
fn fixture(files: &[(&str, &str)]) -> (tempfile::TempDir, Command) {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = 'probe-fixture'\nversion = '0.1.0'\nedition = '2021'\n[workspace]\n",
    )
    .unwrap();
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let status = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline", "--quiet"])
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success());
    let mut template = Command::new("cargo");
    template.current_dir(root).env("CARGO_TARGET_DIR", root.join("target"));
    (temporary, template)
}

fn missed(name: &str, line: usize) -> Missed {
    Missed {
        name: name.to_string(),
        file: "src/lib.rs".to_string(),
        function: Some((line, 1)),
    }
}

fn probed(template: &Command, missed: &[Missed]) -> Result<Vec<String>, String> {
    let metadata = host_files::metadata(template).unwrap();
    let packages = host_files::named_packages(&metadata, &["probe-fixture".to_string()]).unwrap();
    let build = Build {
        template,
        packages: &packages,
        selected: &packages,
        features: &[],
    };
    not_compiled(&build, missed)
}

#[test]
fn a_function_the_build_never_compiles_is_left_out_and_a_compiled_one_stays_missed() {
    let (temporary, template) = fixture(&[("src/lib.rs", LIBRARY)]);
    let missed = [missed("kept", 1), missed("gone", 6), missed("only_in_tests", 11)];
    // only_in_tests compiles in the library's test build.
    assert_eq!(probed(&template, &missed).unwrap(), ["gone"]);
    assert_eq!(
        fs::read_to_string(temporary.path().join("src/lib.rs")).unwrap(),
        LIBRARY
    );
    // The restored file probes the same again.
    assert_eq!(probed(&template, &missed[1..2]).unwrap(), ["gone"]);
}

#[test]
fn binaries_left_unchecked_after_their_library_failed_leave_silent_probes_undecided() {
    let (temporary, template) = fixture(&[
        ("src/lib.rs", LIBRARY),
        ("src/main.rs", "fn main() {\n    probe_fixture::kept(1);\n}\n"),
    ]);
    let error = probed(&template, &[missed("kept", 1), missed("gone", 6)]).unwrap_err();
    assert_eq!(
        error,
        "the probe build checked no binary of probe-fixture after its library failed, so it cannot tell whether \
         these compile:\n  gone\nno test noticed these, which compile:\n  kept"
    );
    assert_eq!(
        fs::read_to_string(temporary.path().join("src/lib.rs")).unwrap(),
        LIBRARY
    );
    // With every probe reported, nothing is left undecided.
    assert!(probed(&template, &[missed("kept", 1)]).unwrap().is_empty());
}

#[test]
fn any_failure_but_a_probe_fails_the_probe_build() {
    let broken = format!("{LIBRARY}\npub fn broken() -> u32 {{\n    \"text\"\n}}\n");
    let (temporary, template) = fixture(&[("src/lib.rs", &broken)]);
    let error = probed(&template, &[missed("gone", 6)]).unwrap_err();
    assert!(
        error.starts_with("the probe build failed on more than its probes:\n"),
        "{error}"
    );
    assert!(error.contains("mismatched types"), "{error}");
    assert_eq!(fs::read_to_string(temporary.path().join("src/lib.rs")).unwrap(), broken);

    let (temporary, template) = fixture(&[("src/lib.rs", LIBRARY)]);
    let error = probed(&template, &[missed("kept", 2)]).unwrap_err();
    assert_eq!(error, "cannot probe src/lib.rs: 2:1 does not start a function: `a + 1`");
    assert_eq!(
        fs::read_to_string(temporary.path().join("src/lib.rs")).unwrap(),
        LIBRARY
    );
}

#[test]
fn probes_follow_attributes_and_comments_before_qualified_function_items() {
    for attributes in [
        "#[allow(clippy::too_many_arguments)]\n",
        "#[doc(hidden)] ",
        "#[cfg_attr(\n    any(), allow(clippy::all, reason = \"[quoted]\\\" ]\")\n)]\n",
        "#[custom([nested([1, 2])], r##\"raw ] \" text\"##)]\n",
        "/// Line doc.\n/** Block doc [ ]. */\n#[inline]\n// Between.\n/* outer /* nested */ */\n#[doc(hidden)]\n",
    ] {
        for header in [
            "fn f() {}",
            "pub(crate) const unsafe fn f() {}",
            "pub(in crate::module) async unsafe extern \"C\" fn f() {}",
            "default fn f<T: Fn()>(arg: T) {}",
            "pub safe extern \"C\" fn f() {}",
        ] {
            let source = format!("{attributes}{header}\n");
            assert_eq!(
                place(&source, &[(1, 1, 0)]).unwrap(),
                format!("{attributes}#[acacia_mutation_probe_0] {header}\n")
            );
        }
    }
}

#[test]
fn attributes_do_not_make_non_function_items_probeable() {
    for source in [
        "#[inline]\npub struct S;",
        "#[doc(hidden)]\nconst VALUE: u32 = 1;",
        "#[doc = \"unterminated]\nfn f() {}",
        "/* unterminated fn f() {}",
        "//! Inner doc\nfn f() {}",
        "#[inline]\nunsafe impl S { fn f() {} }",
    ] {
        assert!(
            place(source, &[(1, 1, 0)])
                .unwrap_err()
                .starts_with("1:1 does not start a function:")
        );
    }
}

#[test]
fn attribute_led_functions_are_classified_and_restored() {
    let source = "#[inline]\n/// Kept.\n#[allow(dead_code)]\npub(crate) const unsafe fn kept() {}\n\n\
                  #[cfg(any())]\n/** Gone. */\n#[doc(\n    hidden\n)]\nfn gone() {}\n";
    let (temporary, template) = fixture(&[("src/lib.rs", source)]);
    assert_eq!(
        probed(&template, &[missed("kept", 1), missed("gone", 6)]).unwrap(),
        ["gone"]
    );
    assert_eq!(fs::read_to_string(temporary.path().join("src/lib.rs")).unwrap(), source);
}

#[test]
fn a_miss_without_a_function_stays_counted_with_or_without_other_probes() {
    let (_temporary, template) = fixture(&[("src/lib.rs", LIBRARY)]);
    let without_function = || Missed {
        function: None,
        file: "no-probe-needed.rs".to_string(),
        ..missed("const", 1)
    };
    assert!(probed(&template, &[without_function()]).unwrap().is_empty());
    assert_eq!(
        probed(
            &template,
            &[
                without_function(),
                missed("gone", 5),
                missed("kept", 1),
                without_function(),
            ]
        )
        .unwrap(),
        ["gone"]
    );
    // With no functions there is no probe build, even if a check would fail.
    let (_temporary, template) = fixture(&[("src/lib.rs", "compile_error!(\"no check needed\");")]);
    assert!(probed(&template, &[without_function()]).unwrap().is_empty());
}
