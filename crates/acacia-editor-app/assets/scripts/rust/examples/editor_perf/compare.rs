//! Two runs side by side.
//!
//! The UI work counters are deterministic, so a compare flags every
//! counter that moved. Timings are not: a compare shows the frame time
//! with its spread and flags a change larger than the spread of either
//! run. A compare reports and never fails.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::report::{Report, ScenarioReport};

/// One measure of one scenario in both runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub scenario: String,
    pub measure: String,
    pub before: String,
    pub after: String,
    pub change: String,
    /// A counter that moved, a frame time that moved by more than its
    /// spread, or a scenario only one run has.
    pub flagged: bool,
}

/// Every measure of every scenario of either run, in the order the runs
/// list their scenarios.
pub fn compare(before: &Report, after: &Report) -> Vec<Row> {
    let mut names: Vec<&str> = Vec::new();
    for scenario in before.scenarios.iter().chain(&after.scenarios) {
        if !names.contains(&scenario.name.as_str()) {
            names.push(&scenario.name);
        }
    }
    let find =
        |report: &Report, name: &str| report.scenarios.iter().find(|s| s.name == name).cloned();
    let mut rows = Vec::new();
    for name in names {
        match (find(before, name), find(after, name)) {
            (Some(before), Some(after)) => scenario_rows(&before, &after, &mut rows),
            (before, after) => {
                let frames = |scenario: Option<ScenarioReport>| {
                    scenario.map_or_else(|| "-".to_owned(), |s| s.frames.to_string())
                };
                rows.push(Row {
                    scenario: name.to_owned(),
                    measure: "frames".to_owned(),
                    before: frames(before),
                    after: frames(after),
                    change: "one run only".to_owned(),
                    flagged: true,
                });
            }
        }
    }
    rows
}

fn scenario_rows(before: &ScenarioReport, after: &ScenarioReport, rows: &mut Vec<Row>) {
    let mut push = |measure: &str, b: String, a: String, change: String, flagged: bool| {
        rows.push(Row {
            scenario: before.name.clone(),
            measure: measure.to_owned(),
            before: b,
            after: a,
            change,
            flagged,
        });
    };
    if before.frames != after.frames {
        push(
            "frames",
            before.frames.to_string(),
            after.frames.to_string(),
            "frames differ".to_owned(),
            true,
        );
    }
    let ms = |us: f64| format!("{:.2}", us / 1_000.0);
    let percent = |b: f64, a: f64| {
        if b > 0.0 {
            format!("{:+.1}%", (a - b) / b * 100.0)
        } else {
            "-".to_owned()
        }
    };
    // A frame time's spread is its standard deviation over the frames.
    let (b, a) = (before.frame_us, after.frame_us);
    push(
        "p50 ms",
        format!("{} ±{}", ms(b.p50), ms(b.stdev)),
        format!("{} ±{}", ms(a.p50), ms(a.stdev)),
        percent(b.p50, a.p50),
        (a.p50 - b.p50).abs() > b.stdev.max(a.stdev),
    );
    let (bp, ap) = (before.phase_mean_us, after.phase_mean_us);
    for (measure, b, a) in [
        ("p90 ms", b.p90, a.p90),
        ("p99 ms", b.p99, a.p99),
        ("worst ms", b.worst_after_settle, a.worst_after_settle),
        ("update ms", bp.update, ap.update),
        ("style ms", bp.style, ap.style),
        ("layout ms", bp.layout, ap.layout),
        ("paint ms", bp.paint, ap.paint),
        ("present ms", bp.present, ap.present),
    ] {
        push(measure, ms(b), ms(a), percent(b, a), false);
    }
    let counters: BTreeSet<&String> = before
        .counters
        .keys()
        .chain(after.counters.keys())
        .collect();
    for counter in counters {
        let b = before.counters.get(counter).copied().unwrap_or(0);
        let a = after.counters.get(counter).copied().unwrap_or(0);
        push(
            counter,
            b.to_string(),
            a.to_string(),
            format!("{:+}", i128::from(a) - i128::from(b)),
            a != b,
        );
    }
}

/// The compare as a table, a `!` before each flagged row, and a count of
/// what moved.
pub fn render(before: &Report, after: &Report, rows: &[Row]) -> String {
    let describe = |report: &Report| {
        format!(
            "{} {} {} {} project {}",
            report.profile, report.os, report.backend, report.adapter, report.project
        )
    };
    let mut out = format!(
        "editor-perf compare\nbefore {}\nafter  {}\n",
        describe(before),
        describe(after)
    );
    let header = ["scenario", "measure", "before", "after", "change"];
    let cells = |row: &Row| {
        [
            row.scenario.clone(),
            row.measure.clone(),
            row.before.clone(),
            row.after.clone(),
            row.change.clone(),
        ]
    };
    let mut widths = header.map(str::len);
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(cells(row)) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |out: &mut String, flag: &str, cells: [String; 5]| {
        let _ = write!(
            out,
            "{flag} {:<w0$}  {:<w1$}",
            cells[0],
            cells[1],
            w0 = widths[0],
            w1 = widths[1]
        );
        for (cell, width) in cells[2..].iter().zip(&widths[2..]) {
            let _ = write!(out, "  {cell:>width$}");
        }
        out.push('\n');
    };
    line(&mut out, " ", header.map(str::to_owned));
    for row in rows {
        line(&mut out, if row.flagged { "!" } else { " " }, cells(row));
    }
    let flagged = rows.iter().filter(|row| row.flagged).count();
    let _ = writeln!(out, "{flagged} flagged of {} rows", rows.len());
    out
}
