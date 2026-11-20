use super::*;

#[test]
fn repeated_workspace_loads_share_sources_but_keep_independent_analysis() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let first = Workspace::load(&root).unwrap();
    let second = Workspace::load(&root).unwrap();
    assert_eq!(first.program.crates.len(), second.program.crates.len());
    let mut compared = 0;
    for (one, two) in first.program.crates.iter().zip(&second.program.crates) {
        assert_eq!(one.package, two.package);
        assert_eq!(one.target, two.target);
        if !one.unit.items.is_empty() {
            assert!(std::ptr::eq(
                one.unit.items.as_ptr(),
                two.unit.items.as_ptr()
            ));
            compared += 1;
        }
    }
    assert!(compared > 0);
    let id = first.program.ids().next().unwrap();
    assert!(!std::rc::Rc::ptr_eq(
        &first.program.callees(id, &[], None, None),
        &second.program.callees(id, &[], None, None),
    ));
}

#[test]
fn fixture_sources_are_read_again_after_an_edit() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("lib.rs");
    std::fs::write(&file, "pub fn before() {}").unwrap();
    let first = workspace_units(directory.path(), &[&file]).unwrap();
    std::fs::write(&file, "pub fn after() {}").unwrap();
    let second = workspace_units(directory.path(), &[&file]).unwrap();
    assert_eq!(first[0].items[0].name, "before");
    assert_eq!(second[0].items[0].name, "after");
}
