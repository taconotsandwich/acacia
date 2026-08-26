use super::*;

fn violation(package: &str, reason: &str) -> Violation {
    Violation {
        package: package.to_owned(),
        reason: reason.to_owned(),
        path: vec!["acacia-runtime".to_owned(), package.to_owned()],
    }
}

#[test]
fn the_recorded_violations_pass_and_nothing_else_does() {
    let recorded = KNOWN_VIOLATIONS
        .iter()
        .map(|(package, _)| violation(package, "recorded"))
        .collect::<Vec<_>>();
    assert!(report(&recorded).is_ok());
}

#[test]
fn an_unrecorded_copyleft_dependency_fails_and_names_its_path() {
    let mut found = KNOWN_VIOLATIONS
        .iter()
        .map(|(package, _)| violation(package, "recorded"))
        .collect::<Vec<_>>();
    found.push(violation("libsomething-sys", "licensed LGPL-3.0-only"));
    let error = report(&found).expect_err("an unrecorded violation must fail");
    assert!(error.contains("libsomething-sys"), "{error}");
    assert!(
        error.contains("acacia-runtime -> libsomething-sys"),
        "{error}"
    );
}

#[test]
fn a_violation_that_no_longer_applies_fails_so_the_list_cannot_go_stale() {
    let error = report(&[]).expect_err("a stale entry must fail");
    for (package, _) in KNOWN_VIOLATIONS {
        assert!(error.contains(package), "{error}");
    }
}

#[test]
fn every_copyleft_family_is_recognised() {
    for license in [
        "GPL-2.0-only",
        "GPL-3.0-or-later",
        "LGPL-2.1-or-later",
        "AGPL-3.0-only",
        "SSPL-1.0",
        "EUPL-1.2",
    ] {
        assert_eq!(copyleft_licence(Some(license)), Some(license));
    }
}

#[test]
fn the_permissive_licences_the_workspace_uses_are_left_alone() {
    for license in [
        "MIT",
        "MIT OR Apache-2.0",
        "Apache-2.0 WITH LLVM-exception",
        "BSD-2-Clause",
        "MPL-2.0",
        "WTFPL",
        "Unicode-3.0",
        // Both of these are in the player's closure today, and both are a
        // choice rather than an obligation: pick the permissive alternative and
        // no copyleft term applies. A substring test rejects both.
        "MIT OR Apache-2.0 OR LGPL-2.1-or-later",
        "Apache-2.0 OR GPL-2.0-only",
        "(MIT OR Apache-2.0) AND Unicode-3.0",
        "Apache-2.0 OR (MIT AND GPL-3.0-only)",
    ] {
        assert_eq!(copyleft_licence(Some(license)), None, "{license}");
    }
    assert_eq!(copyleft_licence(None), None);
}

#[test]
fn a_choice_between_copyleft_licences_is_still_copyleft() {
    // Offering a licensee two copyleft options is not an escape, and neither is
    // burying one inside a conjunction: `AND` means every term applies.
    for license in [
        "GPL-2.0-only OR AGPL-3.0-only",
        "MIT AND GPL-2.0-only",
        "GPL-2.0-only WITH Classpath-exception-2.0",
        "(GPL-2.0-only OR LGPL-3.0-only) AND MIT",
    ] {
        assert_eq!(copyleft_licence(Some(license)), Some(license), "{license}");
    }
}
