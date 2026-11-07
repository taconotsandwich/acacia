use super::*;

#[test]
fn a_copy_reads_its_sources_and_writes_only_its_destination() {
    let fixture = fixture("", "fn main() {}", &[], None);
    let run = step("run", LINUX, &["target/debug/tool"]);
    let build = step("build", LINUX, &["cargo", "build", "-p", "fixture"]);
    let stage = step("stage", LINUX, &["cp", "target/debug/tool", "staged/"]);
    // Copying the bin away replaces nothing a step beside it runs, but a
    // build beside the copy can replace the bin it reads.
    assert!(
        fixture
            .findings(&[run.clone(), stage.clone()], true)
            .is_empty()
    );
    assert_eq!(
        fixture.findings(&[stage, build], true),
        ["stage and build: target/debug/tool"]
    );
    // A copy onto the bin, by name or into its folder, replaces it.
    for destination in ["target/debug/tool", "target/debug/"] {
        let overwrite = step(
            "overwrite",
            LINUX,
            &["cp", "-f", "staged/tool", destination],
        );
        assert_eq!(
            fixture.findings(&[run.clone(), overwrite], true),
            ["run and overwrite: target/debug/tool"]
        );
    }
}
