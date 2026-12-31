//! What a frame of a game costs in a browser. Preparation exports each game
//! through `acacia build` for the web in the release profile, as a player gets
//! it; a run serves the exported bundles and opens each in the pinned browser,
//! whose page script times the frames.
//!
//! The time of a frame is what the page's thread spends on it: the game's own
//! work and its calls into WebGPU, and not what the browser's GPU process or
//! the graphics device does with them. The interval between frames shows
//! whether all of it together keeps up with the display. A web game takes no
//! Rust scripts, so nothing in these worlds moves.

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_browser_test_support::{Browser, Launch, chrome_for_testing};
use acacia_dev_fixtures::bench_games::{Exporter, Game, Objects};
use acacia_web_bundle_server::{WebBundleServer, WebBundleServerOptions};
use serde::Deserialize;

const PAGE_SCRIPT: &str = include_str!("page.js");
/// The game's own shutdown and a missing device both show in here.
const PAGE_ERROR: &str = "document.getElementById('acacia-error')?.textContent ?? globalThis.webFrame.error";
/// The time for a game to load, warm up and draw every measured frame.
const GAME: Duration = Duration::from_secs(120);

pub(crate) struct Case {
    id: &'static str,
    game: Game,
}

const CASES: [Case; 4] = [
    Case {
        id: "web.frame.2d.empty",
        game: Game {
            sample: "sample-2d-minimal",
            objects: None,
        },
    },
    Case {
        id: "web.frame.2d.sprites-1000",
        game: Game {
            sample: "sample-2d-minimal",
            objects: Some(Objects::Sprites),
        },
    },
    Case {
        id: "web.frame.3d.empty",
        game: Game {
            sample: "sample-3d-minimal",
            objects: None,
        },
    },
    Case {
        id: "web.frame.3d.meshes-1000",
        game: Game {
            sample: "sample-3d-minimal",
            objects: Some(Objects::Meshes),
        },
    },
];

/// What the page script measured, in the milliseconds of the page's clock.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frames {
    costs: Vec<f64>,
    intervals: Vec<f64>,
    idle_frames: u32,
    submits_outside_frames: u32,
    covered: f64,
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let result = match arguments.as_slice() {
        [action, root, destination] if action == "prepare" => prepare(Path::new(root), Path::new(destination)),
        [action, destination] if action == "run" => run(Path::new(destination)),
        _ => Err("expected prepare ROOT DEST or run DEST".to_owned()),
    };
    acacia_dev_support::task_exit(result)
}

fn prepare(root: &Path, destination: &Path) -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("web games are exported before a measurement, never during one".to_owned());
    }
    let exporter = Exporter::build(root)?;
    for case in &CASES {
        exporter.export_web(&case.game, &site(destination, case))?;
    }
    Ok(())
}

fn site(destination: &Path, case: &Case) -> PathBuf {
    destination.join("sites").join(case.id)
}

fn run(destination: &Path) -> Result<(), String> {
    let chrome = chrome_for_testing().map_err(|missing| missing.to_string())?;
    let output = std::env::var_os("ACACIA_BENCH_OUTPUT")
        .map(PathBuf::from)
        .ok_or("ACACIA_BENCH_OUTPUT is required to keep what a failed game leaves")?;
    let evidence = output.with_file_name("web-frame-evidence");
    for case in &CASES {
        let evidence = evidence.join(case.id);
        fs::create_dir_all(&evidence).map_err(|error| format!("create {}: {error}", evidence.display()))?;
        play(&chrome, case, &site(destination, case), &evidence);
    }
    Ok(())
}

/// Plays `case`'s game at `site` until its page has timed every frame, and
/// reports them. The browser is open until the frames are judged, so a failure
/// leaves what the page wrote to its console in `evidence`.
fn play(chrome: &Path, case: &Case, site: &Path, evidence: &Path) {
    let server = WebBundleServer::start(site, WebBundleServerOptions::default())
        .unwrap_or_else(|error| panic!("serve {}: {error}", site.display()));
    let mut browser = Browser::launch(
        chrome,
        Launch {
            args: &["--enable-unsafe-webgpu"],
            init_script: Some(PAGE_SCRIPT),
            evidence: Some(evidence),
            ..Launch::default()
        },
    );
    record_context("browser", browser.product());
    browser.navigate(&server.url());
    browser.wait_for(
        &format!("globalThis.webFrame.covered !== null || ({PAGE_ERROR}) !== null"),
        GAME,
    );
    let error = browser.evaluate(PAGE_ERROR);
    assert!(error.is_null(), "the game failed: {error}");
    assert_eq!(browser.errors(), Vec::<String>::new(), "the page reported errors");
    let frames = browser.evaluate("globalThis.webFrame");
    let frames =
        serde_json::from_value(frames.clone()).unwrap_or_else(|error| panic!("read the frames {frames}: {error}"));
    report(case, &frames);
}

fn report(case: &Case, frames: &Frames) {
    assert_eq!(frames.idle_frames, 0, "{}: every frame draws", case.id);
    assert_eq!(
        frames.submits_outside_frames, 0,
        "{}: every draw is part of a timed frame",
        case.id
    );
    let expected = if case.game.objects.is_some() {
        0.1..=0.9
    } else {
        0.0..=0.0
    };
    assert!(
        expected.contains(&frames.covered),
        "{}: the world covers {} of the picture, expected {expected:?}",
        case.id,
        frames.covered
    );
    set_case(case.id);
    record_measurement("nanoseconds", quantile(&frames.costs, 0.5) * 1e6);
    for (suffix, value) in [
        ("p90", quantile(&frames.costs, 0.9)),
        ("interval", quantile(&frames.intervals, 0.5)),
    ] {
        set_case(&format!("{}.{suffix}", case.id));
        record_measurement("nanoseconds", value * 1e6);
    }
}

fn quantile(values: &[f64], quantile: f64) -> f64 {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * quantile).round() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quantile_is_the_nearest_of_the_ordered_values() {
        let values = [4.0, 1.0, 3.0, 2.0, 5.0];
        assert_eq!(quantile(&values, 0.0), 1.0);
        assert_eq!(quantile(&values, 0.5), 3.0);
        assert_eq!(quantile(&values, 0.9), 5.0);
    }
}
