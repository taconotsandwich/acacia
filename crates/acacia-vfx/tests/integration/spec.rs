//! `SPEC.md` is part of the frozen surface: its capability table is a promise
//! about which backend runs what, so it must match the validator's table.

use acacia_vfx::CAPABILITIES;

const SPEC: &str = include_str!("../../SPEC.md");

fn yes(runs: bool) -> String {
    if runs { "yes" } else { "no" }.to_owned()
}

#[test]
fn the_capability_table_matches_the_validator() {
    let section = SPEC
        .split("\n## Backend capabilities\n")
        .nth(1)
        .expect("SPEC.md has a Backend capabilities section");
    let section = section.split("\n## ").next().unwrap();
    let rows: Vec<Vec<String>> = section
        .lines()
        .filter(|line| line.starts_with('|'))
        .skip(2)
        .map(|line| {
            line.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect();
    let expected: Vec<Vec<String>> = CAPABILITIES
        .iter()
        .map(|capability| {
            vec![
                format!("`{}`", capability.path),
                capability.feature.to_owned(),
                yes(capability.cpu),
                yes(capability.gpu),
                yes(capability.two_d),
            ]
        })
        .collect();
    assert_eq!(
        rows, expected,
        "SPEC.md's capability table and CAPABILITIES disagree"
    );
}
