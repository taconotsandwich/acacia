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

use acacia_editor_protocol::build::{BundleSizeGroup, BundleSizeSummary};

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
    staticlib: Option<PathBuf>,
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
    static_lib_bytes: Option<u64>,
    scripts_bytes: u64,
    data_bytes: u64,
    groups: Vec<GroupEntry>,
    /// Grand total minus exe + scripts + data (plist, launch scripts, strays).
    other_bytes: u64,
    total_bytes: u64,
}

impl BundleScan {
    fn to_summary(&self) -> BundleSizeSummary {
        BundleSizeSummary {
            root: self.root.display().to_string(),
            exe_bytes: self.exe_bytes,
            static_lib_bytes: self.static_lib_bytes,
            scripts_bytes: self.scripts_bytes,
            data_bytes: self.data_bytes,
            groups: self
                .groups
                .iter()
                .map(|group| BundleSizeGroup {
                    name: group.name.clone(),
                    bytes: group.bytes,
                })
                .collect(),
            other_bytes: self.other_bytes,
            total_bytes: self.total_bytes,
        }
    }
}

/// Print the bundle size report and return its structured summary. Never fails the build.
pub(super) fn step_size_report(
    ctx: &BuildContext,
    bundle_dir: &Path,
    options: &SizeReportOptions,
) -> Option<BundleSizeSummary> {
    let layout = resolve_layout(bundle_dir, ctx.product_name(), ctx.target);
    let scan = match scan_bundle(&layout) {
        Ok(scan) => scan,
        Err(error) => {
            eprintln!("warning: bundle size report skipped: {error}");
            return None;
        }
    };

    print_full_table(&scan, options);
    Some(scan.to_summary())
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
            staticlib: None,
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
        TargetPlatform::Bare => root.join("acacia-runtime-linkcheck"),
        _ => root.join(product_name),
    };
    let staticlib = (target == TargetPlatform::Bare).then(|| root.join("libacacia_host.a"));
    BundleLayout {
        exe,
        staticlib,
        scripts: root.join("scripts"),
        data: root.join("data"),
        root,
    }
}

fn scan_bundle(layout: &BundleLayout) -> std::io::Result<BundleScan> {
    let total_bytes = dir_size(&layout.root)?;
    let exe_bytes = file_size(&layout.exe);
    let static_lib_bytes = layout.staticlib.as_deref().map(file_size);
    let scripts_bytes = dir_size_opt(&layout.scripts)?;
    let data_bytes = dir_size_opt(&layout.data)?;
    let groups = collect_groups(&layout.data)?;

    let accounted = exe_bytes
        .saturating_add(static_lib_bytes.unwrap_or(0))
        .saturating_add(scripts_bytes)
        .saturating_add(data_bytes);
    let other_bytes = total_bytes.saturating_sub(accounted);

    Ok(BundleScan {
        root: layout.root.clone(),
        exe_bytes,
        static_lib_bytes,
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

fn collect_groups_inner(base: &Path, dir: &Path, groups: &mut Vec<GroupEntry>) -> std::io::Result<()> {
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
    writeln!(output, "bundle size report: {}", scan.root.display()).expect("writing to a String cannot fail");

    let mut rows: Vec<(String, u64)> = vec![("executable".to_string(), scan.exe_bytes)];
    if let Some(static_lib_bytes) = scan.static_lib_bytes {
        rows.push(("staticlib".to_string(), static_lib_bytes));
    }
    rows.push(("scripts".to_string(), scan.scripts_bytes));
    rows.push(("data".to_string(), scan.data_bytes));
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
#[path = "../tests/build/size_report/mod.rs"]
mod tests;
