use super::*;

#[test]
fn an_explicit_base_step_replaces_the_default_wide_step() {
    let inventory = inventory(vec![("acacia-alpha", library_package("acacia_alpha"))]);
    let catalog = policy::parse(policy_fixture(
        "explicit\tbreadth.acacia-alpha\tLibrary cases\tacacia-alpha\ttest|-p|acacia-alpha|--lib\tlib\t600\tnone\tnone\n",
    ))
    .unwrap();
    let rows = generate_rows(&inventory, &catalog, &packages(&["acacia-alpha"])).unwrap();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].args, ["test", "-p", "acacia-alpha", "--lib"]);
    assert!(!libtest(&rows[0]).package_wide);
    assert_eq!(libtest(&rows[0]).suites[0].target, CargoTestTarget::Lib);
}
