use super::*;

fn write_file(path: &Path, bytes: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![b'x'; bytes]).unwrap();
}

#[test]
fn format_bytes_scales_by_decimal_units() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(1_000), "1.0 KB");
    assert_eq!(format_bytes(103_400_000), "103.4 MB");
    assert_eq!(format_bytes(2_500_000_000), "2.5 GB");
}

#[test]
fn group_digits_inserts_thousands_separators() {
    assert_eq!(group_digits(0), "0");
    assert_eq!(group_digits(999), "999");
    assert_eq!(group_digits(1_000), "1,000");
    assert_eq!(group_digits(1_234_567), "1,234,567");
    assert_eq!(group_digits(108_361_594), "108,361,594");
}

#[test]
fn percent_of_handles_zero_whole() {
    assert_eq!(percent_of(10, 0), 0.0);
    assert_eq!(percent_of(50, 200), 25.0);
}

#[test]
fn scan_plain_layout_categorizes_components_and_groups() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("MyGame");
    write_file(&root.join("MyGame"), 4_000); // exe
    write_file(&root.join("scripts/MyGame.dll"), 7_000);
    write_file(&root.join("scripts/coreclr.so"), 1_000);
    write_file(&root.join("data/catalog.bin"), 200);
    write_file(&root.join("data/groups/default.group"), 800);
    write_file(&root.join("data/groups/level1.group"), 500);
    write_file(&root.join("launch.sh"), 50); // other

    let layout = resolve_layout(dir.path(), "MyGame", TargetPlatform::Linux);
    let scan = scan_bundle(&layout).unwrap();

    assert_eq!(scan.exe_bytes, 4_000);
    assert_eq!(scan.scripts_bytes, 8_000);
    assert_eq!(scan.data_bytes, 1_500);
    assert_eq!(scan.other_bytes, 50);
    assert_eq!(scan.total_bytes, 4_000 + 8_000 + 1_500 + 50);

    let names: Vec<&str> = scan.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, vec!["groups/default.group", "groups/level1.group"]);
    assert_eq!(scan.groups[0].bytes, 800);
    assert_eq!(scan.groups[1].bytes, 500);
}

#[test]
fn scan_app_layout_reads_contents_tree() {
    let dir = tempfile::tempdir().unwrap();
    let contents = dir.path().join("MyGame.app/Contents");
    write_file(&contents.join("MacOS/MyGame"), 4_000); // exe
    write_file(&contents.join("Resources/scripts/MyGame.dll"), 9_000);
    write_file(&contents.join("Resources/data/catalog.bin"), 300);
    write_file(&contents.join("Resources/data/groups/default.group"), 700);
    write_file(&contents.join("Info.plist"), 420); // other

    let layout = resolve_layout(dir.path(), "MyGame", TargetPlatform::MacOS);
    let scan = scan_bundle(&layout).unwrap();

    assert_eq!(scan.exe_bytes, 4_000);
    assert_eq!(scan.scripts_bytes, 9_000);
    assert_eq!(scan.data_bytes, 1_000);
    assert_eq!(scan.other_bytes, 420);
    assert_eq!(scan.total_bytes, 4_000 + 9_000 + 1_000 + 420);
    assert_eq!(scan.groups.len(), 1);
    assert_eq!(scan.groups[0].name, "groups/default.group");
    assert_eq!(scan.groups[0].bytes, 700);

    let summary = scan.to_summary();
    assert_eq!(summary.exe_bytes, 4_000);
    assert_eq!(summary.scripts_bytes, 9_000);
    assert_eq!(summary.data_bytes, 1_000);
    assert_eq!(summary.other_bytes, 420);
    assert_eq!(summary.total_bytes, 14_420);
    assert_eq!(summary.groups.len(), 1);
    assert_eq!(summary.groups[0].name, "groups/default.group");
    assert_eq!(summary.groups[0].bytes, 700);
}

#[test]
fn scan_tolerates_missing_scripts_and_data() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Bare");
    write_file(&root.join("Bare"), 1_234);

    let layout = resolve_layout(dir.path(), "Bare", TargetPlatform::Linux);
    let scan = scan_bundle(&layout).unwrap();

    assert_eq!(scan.exe_bytes, 1_234);
    assert_eq!(scan.scripts_bytes, 0);
    assert_eq!(scan.data_bytes, 0);
    assert!(scan.groups.is_empty());
    assert_eq!(scan.total_bytes, 1_234);
    assert_eq!(scan.other_bytes, 0);

    let without_reference = render_full_table(&scan, &SizeReportOptions::default());
    assert!(without_reference.contains("component"));
    assert!(without_reference.contains("total"));
    assert!(!without_reference.contains("reference"));
    assert!(!without_reference.contains("reference delta:"));

    let above_reference = render_full_table(
        &scan,
        &SizeReportOptions {
            reference_bytes: Some(1_000),
        },
    );
    assert!(above_reference.lines().any(|line| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        columns == ["reference", "1,000", "1.0", "KB"]
    }));
    assert!(above_reference.contains("reference delta: +234 (+234 B)"));

    let below_reference = render_full_table(
        &scan,
        &SizeReportOptions {
            reference_bytes: Some(2_000),
        },
    );
    assert!(below_reference.lines().any(|line| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        columns == ["reference", "2,000", "2.0", "KB"]
    }));
    assert!(below_reference.contains("reference delta: -766 (-766 B)"));
}

#[test]
fn resolve_layout_prefers_app_when_present() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("MyGame.app/Contents/MacOS")).unwrap();
    let layout = resolve_layout(dir.path(), "MyGame", TargetPlatform::MacOS);
    assert!(layout.root.ends_with("MyGame.app"));
    assert!(layout.exe.ends_with("Contents/MacOS/MyGame"));
    assert!(layout.data.ends_with("Contents/Resources/data"));
}

#[test]
fn scan_bare_layout_reports_the_staticlib_row() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("BareGame");
    write_file(&root.join("acacia-runtime-linkcheck"), 4_000);
    write_file(&root.join("libacacia_host.a"), 7_000);
    write_file(&root.join("acacia_host.h"), 300);
    write_file(&root.join("data/content.image"), 2_000);

    let layout = resolve_layout(dir.path(), "BareGame", TargetPlatform::Bare);
    let scan = scan_bundle(&layout).unwrap();
    let table = render_full_table(&scan, &SizeReportOptions::default());

    assert_eq!(scan.exe_bytes, 4_000);
    assert_eq!(scan.static_lib_bytes, Some(7_000));
    assert_eq!(scan.to_summary().static_lib_bytes, Some(7_000));
    assert_eq!(scan.data_bytes, 2_000);
    assert_eq!(scan.other_bytes, 300);
    assert!(table.lines().any(|line| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        columns == ["staticlib", "7,000", "7.0", "KB", "52.6%"]
    }));
}

#[test]
fn render_table_omits_staticlib_for_desktop_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("MyGame");
    write_file(&root.join("MyGame"), 4_000);

    let layout = resolve_layout(dir.path(), "MyGame", TargetPlatform::Linux);
    let scan = scan_bundle(&layout).unwrap();
    let table = render_full_table(&scan, &SizeReportOptions::default());

    assert_eq!(scan.static_lib_bytes, None);
    assert_eq!(scan.to_summary().static_lib_bytes, None);
    assert!(!table.lines().any(|line| line.contains("staticlib")));
}
