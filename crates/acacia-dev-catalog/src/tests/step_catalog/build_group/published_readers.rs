use super::*;

#[test]
fn catalog_keeps_each_published_executor_and_its_owned_target_folder() {
    let mut inventory = inventory();
    let package = inventory.packages.remove("fixture").unwrap();
    inventory
        .packages
        .insert("acacia-acceptance".to_owned(), package);
    let publisher = |id, output, options: &[&str]| {
        let mut args = vec![
            "cargo",
            "test",
            "--locked",
            "-p",
            "acacia-acceptance",
            "--test",
            "suite",
        ];
        args.extend(options);
        let mut producer = step(id, &args);
        producer.lines.push(owned(&[
            "cargo",
            "run",
            "-p",
            "acacia-acceptance",
            "--locked",
            "--",
            "partition",
            "automated/test",
            output,
        ]));
        producer
    };
    let steps = [
        publisher("first", "evidence/first", &[]),
        publisher(
            "second",
            "evidence/second",
            &[
                "--features",
                "other",
                "--target-dir",
                "target/acacia-dev/second",
            ],
        ),
        publisher(
            "unrelated",
            "evidence/unrelated",
            &["--no-default-features"],
        ),
        step(
            "reader",
            &[
                "cargo",
                "run",
                "-p",
                "acacia-acceptance",
                "--locked",
                "--",
                "catalog",
                "evidence/first",
                "/workspace/evidence/second",
            ],
        ),
    ];
    let groups = build_groups(Path::new(ROOT), &inventory, &steps, &|_| None);
    let named = |id| groups.iter().find(|group| group.id == id).unwrap();
    let reader = named("reader");
    assert_eq!(reader.group, None);
    assert_eq!(reader.list, None);
    let expected = [
        named("first").group.clone().unwrap(),
        named("second").group.clone().unwrap(),
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();
    assert_eq!(
        reader.reads.iter().cloned().collect::<BTreeSet<_>>(),
        expected
    );
    assert!(
        !reader
            .reads
            .contains(named("unrelated").group.as_ref().unwrap())
    );
    assert_eq!(reader.folders, [format!("{ROOT}/target/acacia-dev/second")]);
}

#[test]
fn workspace_catalog_keeps_its_scenario_executors_until_validation() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let steps = catalog_steps(&root).unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let groups = build_groups(&root, &inventory, &steps, &|_| None);
    let catalog = steps
        .iter()
        .find(|step| step.id == "acceptance.host-catalog")
        .unwrap();
    let expected = groups
        .iter()
        .filter(|group| catalog.dependencies.contains(&group.id))
        .filter_map(|group| group.group.clone())
        .collect::<BTreeSet<_>>();
    assert!(!expected.is_empty());
    let reader = groups.iter().find(|group| group.id == catalog.id).unwrap();
    assert_eq!(
        reader.reads.iter().cloned().collect::<BTreeSet<_>>(),
        expected
    );
    assert_eq!(reader.list, None);
}
