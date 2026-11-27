use crate::ShaderGroup;

#[test]
fn every_clause_requires_one_enabled_alternative() {
    let group = ShaderGroup {
        name: "fixture",
        requires: &[&["particles2d", "particles3d"], &["lighting"]],
        sets: &[],
    };
    for (packages, expected) in [
        (&[][..], false),
        (&["particles2d"][..], false),
        (&["lighting"][..], false),
        (&["particles2d", "lighting"][..], true),
        (&["lighting", "particles3d"][..], true),
        (&["particles2d", "particles3d", "lighting"][..], true),
        (&["particles2d", "particles2d"][..], false),
        (&["unrelated", "lighting"][..], false),
    ] {
        assert_eq!(group.selected_by(packages), expected, "{packages:?}");
    }
}

#[test]
fn package_matching_is_exact_for_owned_strings() {
    let group = ShaderGroup {
        name: "fixture",
        requires: &[&["lighting"]],
        sets: &[],
    };
    assert!(group.selected_by(&[String::from("lighting")]));
    assert!(!group.selected_by(&[String::from("lighting-extra")]));
}

#[test]
fn no_clauses_are_unconditional_and_an_empty_clause_is_unsatisfiable() {
    let unconditional = ShaderGroup {
        name: "fixture",
        requires: &[],
        sets: &[],
    };
    let impossible = ShaderGroup {
        name: "fixture",
        requires: &[&[]],
        sets: &[],
    };
    assert!(unconditional.selected_by::<&str>(&[]));
    assert!(!impossible.selected_by(&["fixture"]));
}
