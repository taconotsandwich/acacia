use super::*;

#[test]
fn explicit_variant_and_default_rows_obey_the_packages_host_support() {
    let inventory = inventory(vec![(
        "acacia-audio-session-editor",
        library_package("acacia_audio_session_editor"),
    )]);
    for policy in [
        "explicit\tbreadth.acacia-audio-session-editor\tAudio editor tests\tacacia-audio-session-editor\ttest|-p|acacia-audio-session-editor|--lib\tlib\t600\tnone\tnone\n",
        "variant\tbreadth.acacia-audio-session-editor.full\t-\tacacia-audio-session-editor\ttest|-p|acacia-audio-session-editor\t-\t600\tnone\tnone\n",
        "",
    ] {
        let catalog = policy::parse(policy_fixture(policy)).unwrap();
        let mut rows = generate_rows(
            &inventory,
            &catalog,
            &packages(&["acacia-audio-session-editor"]),
        )
        .unwrap();
        labels::label(&mut rows, &BTreeMap::new(), &[]).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert!(!Host::Windows.admits(row.host.name()), "{}", row.id);
        assert!(Host::MacOsAarch64.admits(row.host.name()), "{}", row.id);
        assert!(Host::LinuxX86_64.admits(row.host.name()), "{}", row.id);
    }
}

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
