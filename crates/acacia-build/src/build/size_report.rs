//! Per-component bundle size report.
//!
//! Runs at the very end of `cmd_build` over the produced bundle. It is purely
//! read-only and best-effort: any IO error degrades to a warning and skips the
//! report, so it can never fail an otherwise successful build.
//!
//! Totals are uncompressed on-disk byte counts, computed by summing each file's
//! logical length over the expanded bundle directory. Compression internal to
//! a group does not change that group's on-disk size.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use super::BuildContext;
use crate::platform::TargetPlatform;

/// Options controlling the size report emitted at the end of a build.
#[derive(Clone, Copy, Debug, Default)]
pub struct SizeReportOptions {
    /// Optional informational size reference used to calculate the bundle delta.
    pub reference_bytes: Option<u64>,
}

/// Where the report expects to find each component inside a produced bundle.
/// Resolved for both the plain desktop layout and the macOS `.app` layout.
struct BundleLayout {
    /// Directory whose entire recursive contents count toward the total (the
    /// `.app` directory, or the plain per-product directory).
    root: PathBuf,
    exe: PathBuf,
    scripts: PathBuf,
    data: PathBuf,
}

struct GroupEntry {
    /// Path relative to the data directory, e.g. `groups/default.group`.
    name: String,
    bytes: u64,
}

struct BundleScan {
    root: PathBuf,
    exe_bytes: u64,
    scripts_bytes: u64,
    data_bytes: u64,
    groups: Vec<GroupEntry>,
    /// Grand total minus exe + scripts + data (plist, launch scripts, strays).
    other_bytes: u64,
    total_bytes: u64,
}

/// Print the bundle size report. Never fails the build.
pub(super) fn step_size_report(ctx: &BuildContext, bundle_dir: &Path, options: &SizeReportOptions) {
    let layout = resolve_layout(bundle_dir, &ctx.product_name(), ctx.target);
    let scan = match scan_bundle(&layout) {
        Ok(scan) => scan,
        Err(error) => {
            eprintln!("warning: bundle size report skipped: {error}");
            return;
        }
    };

    print_full_table(&scan, options);
}

/// Locate the executable, scripts, and data paths for whichever layout the
/// bundle step produced. The macOS `.app` nests them under `Contents`; the
/// plain desktop layout keeps them beside the executable.
fn resolve_layout(bundle_dir: &Path, product_name: &str, target: TargetPlatform) -> BundleLayout {
    let app_dir = bundle_dir.join(format!("{product_name}.app"));
    let contents = app_dir.join("Contents");
    if contents.is_dir() {
        let resources = contents.join("Resources");
        return BundleLayout {
            exe: contents.join("MacOS").join(product_name),
            scripts: resources.join("scripts"),
            data: resources.join("data"),
            root: app_dir,
        };
    }

    // Plain desktop layout: the bundle step writes a directory named after the
    // product. Fall back to the bundle dir itself if that directory is absent.
    let plain_dir = bundle_dir.join(product_name);
    let root = if plain_dir.is_dir() {
        plain_dir
    } else {
        bundle_dir.to_path_buf()
    };
    let exe = match target {
        TargetPlatform::Windows => root.join(format!("{product_name}.exe")),
        _ => root.join(product_name),
    };
    BundleLayout {
        exe,
        scripts: root.join("scripts"),
        data: root.join("data"),
        root,
    }
}

fn scan_bundle(layout: &BundleLayout) -> std::io::Result<BundleScan> {
    let total_bytes = dir_size(&layout.root)?;
    let exe_bytes = file_size(&layout.exe);
    let scripts_bytes = dir_size_opt(&layout.scripts)?;
    let data_bytes = dir_size_opt(&layout.data)?;
    let groups = collect_groups(&layout.data)?;

    let accounted = exe_bytes
        .saturating_add(scripts_bytes)
        .saturating_add(data_bytes);
    let other_bytes = total_bytes.saturating_sub(accounted);

    Ok(BundleScan {
        root: layout.root.clone(),
        exe_bytes,
        scripts_bytes,
        data_bytes,
        groups,
        other_bytes,
        total_bytes,
    })
}

fn file_size(path: &Path) -> u64 {
    // `symlink_metadata` never follows a link, so a stray symlink is counted as
    // its own tiny entry rather than double-counting the target.
    std::fs::symlink_metadata(path)
        .map(|meta| if meta.is_file() { meta.len() } else { 0 })
        .unwrap_or(0)
}

fn dir_size_opt(dir: &Path) -> std::io::Result<u64> {
    if !dir.exists() {
        return Ok(0);
    }
    dir_size(dir)
}

fn dir_size(dir: &Path) -> std::io::Result<u64> {
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        // `DirEntry::metadata` does not traverse symlinks, so symlinked
        // directories are treated as leaf entries and never recursed into.
        let meta = entry.metadata()?;
        if meta.is_dir() {
            total = total.saturating_add(dir_size(&entry.path())?);
        } else {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

fn collect_groups(data_dir: &Path) -> std::io::Result<Vec<GroupEntry>> {
    let mut groups = Vec::new();
    if !data_dir.exists() {
        return Ok(groups);
    }
    collect_groups_inner(data_dir, data_dir, &mut groups)?;
    groups.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(groups)
}

fn collect_groups_inner(
    base: &Path,
    dir: &Path,
    groups: &mut Vec<GroupEntry>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let path = entry.path();
        if meta.is_dir() {
            collect_groups_inner(base, &path, groups)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("group") {
            let name = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            groups.push(GroupEntry {
                name,
                bytes: meta.len(),
            });
        }
    }
    Ok(())
}

fn print_full_table(scan: &BundleScan, options: &SizeReportOptions) {
    eprint!("{}", render_full_table(scan, options));
}

fn render_full_table(scan: &BundleScan, options: &SizeReportOptions) -> String {
    let mut output = String::new();
    writeln!(output, "bundle size report: {}", scan.root.display())
        .expect("writing to a String cannot fail");

    let mut rows: Vec<(String, u64)> = vec![
        ("executable".to_string(), scan.exe_bytes),
        ("scripts".to_string(), scan.scripts_bytes),
        ("data".to_string(), scan.data_bytes),
    ];
    for group in &scan.groups {
        rows.push((format!("  {}", group.name), group.bytes));
    }
    rows.push(("other".to_string(), scan.other_bytes));

    let mut label_w = "component".len().max("total".len());
    let mut bytes_w = "bytes".len().max(group_digits(scan.total_bytes).len());
    let mut human_w = "size".len().max(format_bytes(scan.total_bytes).len());
    for (label, bytes) in &rows {
        label_w = label_w.max(label.len());
        bytes_w = bytes_w.max(group_digits(*bytes).len());
        human_w = human_w.max(format_bytes(*bytes).len());
    }
    if let Some(reference_bytes) = options.reference_bytes {
        bytes_w = bytes_w.max(group_digits(reference_bytes).len());
        human_w = human_w.max(format_bytes(reference_bytes).len());
    }

    writeln!(
        output,
        "  {:<label_w$}  {:>bytes_w$}  {:>human_w$}  {:>7}",
        "component", "bytes", "size", "% total",
    )
    .expect("writing to a String cannot fail");
    for (label, bytes) in &rows {
        writeln!(
            output,
            "  {:<label_w$}  {:>bytes_w$}  {:>human_w$}  {:>6.1}%",
            label,
            group_digits(*bytes),
            format_bytes(*bytes),
            percent_of(*bytes, scan.total_bytes),
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(
        output,
        "  {:<label_w$}  {:>bytes_w$}  {:>human_w$}  {:>6.1}%",
        "total",
        group_digits(scan.total_bytes),
        format_bytes(scan.total_bytes),
        100.0,
    )
    .expect("writing to a String cannot fail");

    if let Some(reference_bytes) = options.reference_bytes {
        writeln!(
            output,
            "  {:<label_w$}  {:>bytes_w$}  {:>human_w$}",
            "reference",
            group_digits(reference_bytes),
            format_bytes(reference_bytes),
        )
        .expect("writing to a String cannot fail");

        if scan.total_bytes >= reference_bytes {
            let delta = scan.total_bytes - reference_bytes;
            writeln!(
                output,
                "  reference delta: +{} (+{})",
                group_digits(delta),
                format_bytes(delta),
            )
            .expect("writing to a String cannot fail");
        } else {
            let delta = reference_bytes - scan.total_bytes;
            writeln!(
                output,
                "  reference delta: -{} (-{})",
                group_digits(delta),
                format_bytes(delta),
            )
            .expect("writing to a String cannot fail");
        }
    }

    output
}

fn percent_of(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64 * 100.0
    }
}

/// Human-readable size using decimal (1000-based) units, matching how the size
/// reference is normally quoted. One decimal place above bytes, whole bytes
/// below.
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// Group an integer with thousands separators, e.g. `1234567` -> `1,234,567`.
fn group_digits(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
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
}
