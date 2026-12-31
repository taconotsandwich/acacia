//! What a release frame of a game costs on an Android emulator or an iOS
//! Simulator. Preparation exports each game through `acacia build` in the
//! release profile with the opt-in `frame-timing` reporter enabled and
//! assembles the installable APK or Simulator `.app`; a run launches each
//! artifact through `acacia-target-device-runner`, waits for its
//! `ACACIA_FRAME_TIMING` summary line, and records median, p90, and interval
//! frame times in nanoseconds.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::{Duration, Instant},
};

use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_build::TargetPlatform;
use acacia_dev_fixtures::bench_games::{Exporter, Game, Objects, fixture_env};
use serde::{Deserialize, Serialize};

const WARMUP_FRAMES: usize = 60;
const MEASURED_FRAMES: usize = 120;
const FRAME_TIMING_PREFIX: &str = "ACACIA_FRAME_TIMING ";
const LAUNCH_WARMUP_KEY: &str = "bench.frametiming.warmup";
const LAUNCH_SAMPLES_KEY: &str = "bench.frametiming.samples";
const DEVICE_RUN_TIMEOUT_SECS: u64 = 180;
const DEVICE_RUN_DEADLINE_SECS: u64 = 240;
const ANDROID_SERIAL_ENV: &str = "ACACIA_BENCH_ANDROID_SERIAL";
const IOS_SIMULATOR_ENV: &str = "ACACIA_BENCH_IOS_SIMULATOR";
const TARGET_DEVICE_RUNNER_ENV: &str = "ACACIA_TARGET_DEVICE_RUNNER_PATH";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Platform {
    Android,
    Ios,
}

impl Platform {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            other => Err(format!(
                "unknown mobile platform `{other}`; expected `android` or `ios`"
            )),
        }
    }

    fn cases(self) -> &'static [Case] {
        match self {
            Self::Android => &ANDROID_CASES,
            Self::Ios => &IOS_CASES,
        }
    }

    fn target_platform(self) -> TargetPlatform {
        match self {
            Self::Android => TargetPlatform::Android,
            Self::Ios => TargetPlatform::IosSimulator,
        }
    }

    fn context_label(self) -> &'static str {
        match self {
            Self::Android => "android-emulator",
            Self::Ios => "ios-simulator",
        }
    }

    fn unavailable_tag(self) -> &'static str {
        match self {
            Self::Android => "android-emulator-frame",
            Self::Ios => "ios-simulator-frame",
        }
    }

    fn device_env(self) -> &'static str {
        match self {
            Self::Android => ANDROID_SERIAL_ENV,
            Self::Ios => IOS_SIMULATOR_ENV,
        }
    }
}

struct Case {
    id: &'static str,
    game: Game,
}

const ANDROID_CASES: [Case; 4] = [
    Case {
        id: "android.frame.2d.empty",
        game: Game {
            sample: "sample-2d-minimal",
            objects: None,
        },
    },
    Case {
        id: "android.frame.2d.sprites-1000",
        game: Game {
            sample: "sample-2d-minimal",
            objects: Some(Objects::Sprites),
        },
    },
    Case {
        id: "android.frame.3d.empty",
        game: Game {
            sample: "sample-3d-minimal",
            objects: None,
        },
    },
    Case {
        id: "android.frame.3d.meshes-1000",
        game: Game {
            sample: "sample-3d-minimal",
            objects: Some(Objects::Meshes),
        },
    },
];

const IOS_CASES: [Case; 4] = [
    Case {
        id: "ios.frame.2d.empty",
        game: Game {
            sample: "sample-2d-minimal",
            objects: None,
        },
    },
    Case {
        id: "ios.frame.2d.sprites-1000",
        game: Game {
            sample: "sample-2d-minimal",
            objects: Some(Objects::Sprites),
        },
    },
    Case {
        id: "ios.frame.3d.empty",
        game: Game {
            sample: "sample-3d-minimal",
            objects: None,
        },
    },
    Case {
        id: "ios.frame.3d.meshes-1000",
        game: Game {
            sample: "sample-3d-minimal",
            objects: Some(Objects::Meshes),
        },
    },
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct PreparedSuite {
    platform: String,
    warmup: usize,
    samples: usize,
    cases: Vec<PreparedCase>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct PreparedCase {
    id: String,
    app_name: String,
    identifier: String,
    artifact_rel: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FrameTimingSummary {
    median_ns: u64,
    p90_ns: u64,
    interval_ns: u64,
    samples: usize,
    warmup: usize,
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let result = match arguments.as_slice() {
        [action, root, destination, platform] if action == "prepare" => {
            Platform::parse(platform).and_then(|platform| prepare(Path::new(root), Path::new(destination), platform))
        }
        [action, destination, platform] if action == "run" => {
            Platform::parse(platform).and_then(|platform| run(Path::new(destination), platform))
        }
        _ => Err("expected prepare ROOT DEST android|ios or run DEST android|ios".to_owned()),
    };
    acacia_dev_support::task_exit(result)
}

fn prepare(root: &Path, destination: &Path, platform: Platform) -> Result<(), String> {
    if env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("mobile games are exported before a measurement, never during one".to_owned());
    }
    if platform == Platform::Ios && !cfg!(target_os = "macos") {
        eprintln!("ACACIA_BENCH_UNAVAILABLE:{}", platform.unavailable_tag());
        return Err("iOS Simulator benchmarks require macOS".to_owned());
    }
    let exporter = Exporter::build(root)?;
    let warmup_text = WARMUP_FRAMES.to_string();
    let samples_text = MEASURED_FRAMES.to_string();
    let launch = [
        (LAUNCH_WARMUP_KEY, warmup_text.as_str()),
        (LAUNCH_SAMPLES_KEY, samples_text.as_str()),
    ];
    let mut prepared_cases = Vec::with_capacity(platform.cases().len());
    for case in platform.cases() {
        let case_dir = destination.join("apps").join(case.id);
        let built = exporter.export_mobile(&case.game, platform.target_platform(), &launch, &case_dir)?;
        prepared_cases.push(PreparedCase {
            id: case.id.to_owned(),
            app_name: built.app_name,
            identifier: built.identifier,
            artifact_rel: format!("apps/{}/{}", case.id, built.artifact_rel),
        });
    }
    let suite = PreparedSuite {
        platform: platform.context_label().to_owned(),
        warmup: WARMUP_FRAMES,
        samples: MEASURED_FRAMES,
        cases: prepared_cases,
    };
    fs::create_dir_all(destination).map_err(|error| format!("create {}: {error}", destination.display()))?;
    let encoded =
        serde_json::to_vec_pretty(&suite).map_err(|error| format!("serialize prepared mobile suite: {error}"))?;
    let manifest_path = destination.join("prepared.json");
    fs::write(&manifest_path, encoded).map_err(|error| format!("write {}: {error}", manifest_path.display()))
}

fn run(destination: &Path, platform: Platform) -> Result<(), String> {
    if platform == Platform::Ios && !cfg!(target_os = "macos") {
        eprintln!("ACACIA_BENCH_UNAVAILABLE:{}", platform.unavailable_tag());
        return Err("iOS Simulator benchmarks require macOS".to_owned());
    }
    let device = resolve_device(platform, |key| env::var(key).ok())?;
    let runner = fixture_env(TARGET_DEVICE_RUNNER_ENV, "target-device-runner")?;
    let output = env::var_os("ACACIA_BENCH_OUTPUT")
        .map(PathBuf::from)
        .ok_or("ACACIA_BENCH_OUTPUT is required to keep captured mobile logs")?;
    let evidence = output.with_file_name(format!("{}-evidence", platform.context_label()));
    record_context("mobile-target", platform.context_label());
    run_with(
        destination,
        platform,
        &runner,
        &device,
        &evidence,
        |case_id, summary| {
            set_case(case_id);
            record_measurement("nanoseconds", summary.median_ns as f64);
            set_case(&format!("{case_id}.p90"));
            record_measurement("nanoseconds", summary.p90_ns as f64);
            set_case(&format!("{case_id}.interval"));
            record_measurement("nanoseconds", summary.interval_ns as f64);
        },
    )
}

fn resolve_device(platform: Platform, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let variable = platform.device_env();
    let Some(raw) = lookup(variable).filter(|value| !value.trim().is_empty()) else {
        eprintln!("ACACIA_BENCH_UNAVAILABLE:{}", platform.unavailable_tag());
        return Err(format!("{variable} is not set"));
    };
    let trimmed = raw.trim();
    match platform {
        Platform::Android => {
            if let Err(error) = validate_android_emulator_serial(trimmed) {
                eprintln!("ACACIA_BENCH_UNAVAILABLE:{}", platform.unavailable_tag());
                return Err(error);
            }
        }
        Platform::Ios => validate_ios_simulator_id(trimmed)?,
    }
    Ok(trimmed.to_owned())
}

fn validate_android_emulator_serial(serial: &str) -> Result<(), String> {
    if serial.is_empty() || serial.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(format!("invalid Android emulator serial `{serial}`"));
    }
    let suffix = serial
        .strip_prefix("emulator-")
        .ok_or_else(|| format!("android-frame targets an Android emulator (`emulator-<port>`), not `{serial}`"))?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "android-frame emulator serial must be `emulator-<port>`, got `{serial}`"
        ));
    }
    Ok(())
}

fn validate_ios_simulator_id(udid: &str) -> Result<(), String> {
    if udid.is_empty() || udid.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(format!("invalid iOS Simulator identifier `{udid}`"));
    }
    Ok(())
}

fn runner_arguments(
    platform: Platform,
    case: &PreparedCase,
    artifact: &Path,
    device: &str,
    log_out: &Path,
) -> Vec<String> {
    let mut args = match platform {
        Platform::Android => vec![
            "android".to_owned(),
            "--apk".to_owned(),
            artifact.display().to_string(),
            "--package".to_owned(),
            case.identifier.clone(),
        ],
        Platform::Ios => vec![
            "ios-sim".to_owned(),
            "--app".to_owned(),
            artifact.display().to_string(),
            "--bundle-id".to_owned(),
            case.identifier.clone(),
            "--app-name".to_owned(),
            case.app_name.clone(),
        ],
    };
    args.extend([
        "--device".to_owned(),
        device.to_owned(),
        "--timeout-secs".to_owned(),
        DEVICE_RUN_TIMEOUT_SECS.to_string(),
        "--log-out".to_owned(),
        log_out.display().to_string(),
        "--expect-log".to_owned(),
        FRAME_TIMING_PREFIX.to_owned(),
    ]);
    args
}

fn run_with(
    destination: &Path,
    platform: Platform,
    runner: &Path,
    device: &str,
    evidence: &Path,
    mut record: impl FnMut(&str, FrameTimingSummary),
) -> Result<(), String> {
    let manifest_path = destination.join("prepared.json");
    let raw = fs::read(&manifest_path).map_err(|error| format!("read {}: {error}", manifest_path.display()))?;
    let suite: PreparedSuite =
        serde_json::from_slice(&raw).map_err(|error| format!("parse {}: {error}", manifest_path.display()))?;
    if suite.platform != platform.context_label() {
        return Err(format!(
            "prepared suite platform {:?} does not match {:?}",
            suite.platform,
            platform.context_label()
        ));
    }
    fs::create_dir_all(evidence).map_err(|error| format!("create {}: {error}", evidence.display()))?;
    for case in &suite.cases {
        let artifact = destination.join(&case.artifact_rel);
        let log_out = evidence.join(format!("{}.log", case.id));
        let mut command = Command::new(runner);
        command.args(runner_arguments(platform, case, &artifact, device, &log_out));
        let deadline = Instant::now() + Duration::from_secs(DEVICE_RUN_DEADLINE_SECS);
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            "mobile frame benchmark runner",
            Some(deadline),
            &|| false,
            &[],
        )
        .map_err(|error| format!("{}: run target-device-runner: {error}", case.id))?;
        if !output.status.success() {
            return Err(format!(
                "{}: target-device-runner exited with {}:\nstdout:\n{}\nstderr:\n{}",
                case.id,
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let log_text = fs::read_to_string(&log_out)
            .map_err(|error| format!("{}: read {}: {error}", case.id, log_out.display()))?;
        let summary = parse_frame_timing_log(&log_text, suite.warmup, suite.samples)
            .map_err(|error| format!("{}: {error}", case.id))?;
        record(&case.id, summary);
    }
    Ok(())
}

fn parse_frame_timing_log(
    log: &str,
    expected_warmup: usize,
    expected_samples: usize,
) -> Result<FrameTimingSummary, String> {
    let payload = log
        .lines()
        .find_map(|line| {
            let index = line.find(FRAME_TIMING_PREFIX)?;
            Some(&line[index + FRAME_TIMING_PREFIX.len()..])
        })
        .ok_or_else(|| format!("missing `{FRAME_TIMING_PREFIX}` summary line in device log"))?;

    let mut median_ns = None;
    let mut p90_ns = None;
    let mut interval_ns = None;
    let mut samples = None;
    let mut warmup = None;

    for token in payload.split_whitespace() {
        let Some((key, value)) = token.split_once('=') else {
            continue;
        };
        match key {
            "median_ns" => median_ns = Some(parse_u64(key, value)?),
            "p90_ns" => p90_ns = Some(parse_u64(key, value)?),
            "interval_ns" => interval_ns = Some(parse_u64(key, value)?),
            "samples" => samples = Some(parse_usize(key, value)?),
            "warmup" => warmup = Some(parse_usize(key, value)?),
            _ => {}
        }
    }

    let summary = FrameTimingSummary {
        median_ns: median_ns.ok_or("missing `median_ns` in frame-timing summary")?,
        p90_ns: p90_ns.ok_or("missing `p90_ns` in frame-timing summary")?,
        interval_ns: interval_ns.ok_or("missing `interval_ns` in frame-timing summary")?,
        samples: samples.ok_or("missing `samples` in frame-timing summary")?,
        warmup: warmup.ok_or("missing `warmup` in frame-timing summary")?,
    };
    if summary.samples != expected_samples {
        return Err(format!(
            "frame-timing summary reported {} samples, expected {expected_samples}",
            summary.samples
        ));
    }
    if summary.warmup != expected_warmup {
        return Err(format!(
            "frame-timing summary reported {} warmup frames, expected {expected_warmup}",
            summary.warmup
        ));
    }
    if summary.median_ns == 0 || summary.interval_ns == 0 {
        return Err("frame-timing summary must report non-zero median and interval".to_owned());
    }
    if summary.p90_ns < summary.median_ns {
        return Err(format!(
            "frame-timing p90 ({}) is below median ({})",
            summary.p90_ns, summary.median_ns
        ));
    }
    Ok(summary)
}

fn parse_u64(key: &str, value: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .map_err(|error| format!("invalid `{key}` value `{value}`: {error}"))
}

fn parse_usize(key: &str, value: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|error| format!("invalid `{key}` value `{value}`: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_serial_validation_accepts_emulators_and_rejects_physical_phones() {
        validate_android_emulator_serial("emulator-5554").unwrap();
        validate_android_emulator_serial("emulator-5556").unwrap();
        for rejected in [
            "",
            "emulator-",
            "emulator-abc",
            "R5CT1234567",
            "192.168.1.25:5555",
            "emulator-5554 extra",
        ] {
            assert!(
                validate_android_emulator_serial(rejected).is_err(),
                "expected `{rejected}` to be rejected"
            );
        }
    }

    #[test]
    fn resolve_device_rejects_missing_or_blank_environment_variables() {
        assert!(resolve_device(Platform::Android, |_| None).is_err());
        assert!(resolve_device(Platform::Android, |_| Some("   ".to_owned())).is_err());
        assert_eq!(
            resolve_device(Platform::Android, |_| Some("emulator-5554".to_owned())).unwrap(),
            "emulator-5554"
        );
        assert!(resolve_device(Platform::Ios, |_| None).is_err());
        assert_eq!(
            resolve_device(Platform::Ios, |_| Some(
                "00000000-1111-2222-3333-444444444444".to_owned()
            ))
            .unwrap(),
            "00000000-1111-2222-3333-444444444444"
        );
    }

    #[test]
    fn parse_frame_timing_log_extracts_summary_from_logcat_and_oslog_lines() {
        let logcat = concat!(
            "I/acacia  ( 4210): starting Acacia project 'sample-2d-minimal'\n",
            "I/acacia  ( 4210): 2026-12-29T10:00:00Z INFO acacia_winit::frame_timing: ",
            "ACACIA_FRAME_TIMING median_ns=4200000 p90_ns=5100000 ",
            "interval_ns=16666000 samples=120 warmup=60\n",
        );
        let summary = parse_frame_timing_log(logcat, 60, 120).unwrap();
        assert_eq!(
            summary,
            FrameTimingSummary {
                median_ns: 4_200_000,
                p90_ns: 5_100_000,
                interval_ns: 16_666_000,
                samples: 120,
                warmup: 60,
            }
        );

        assert!(parse_frame_timing_log("no timing marker here\n", 60, 120).is_err());
        assert!(
            parse_frame_timing_log(
                "ACACIA_FRAME_TIMING median_ns=4000 p90_ns=5000 interval_ns=16000 samples=10 warmup=60\n",
                60,
                120
            )
            .is_err()
        );
        assert!(
            parse_frame_timing_log(
                "ACACIA_FRAME_TIMING median_ns=5000 p90_ns=4000 interval_ns=16000 samples=120 warmup=60\n",
                60,
                120
            )
            .is_err()
        );
        assert!(
            parse_frame_timing_log(
                "ACACIA_FRAME_TIMING median_ns=0 p90_ns=4000 interval_ns=16000 samples=120 warmup=60\n",
                60,
                120
            )
            .is_err()
        );
    }

    #[test]
    fn runner_arguments_match_android_emulator_and_ios_simulator_cli() {
        let case = PreparedCase {
            id: "android.frame.2d.empty".to_owned(),
            app_name: "sample-2d-minimal".to_owned(),
            identifier: "com.acacia.sample_2d_minimal".to_owned(),
            artifact_rel: "apps/android.frame.2d.empty/app-release.apk".to_owned(),
        };
        let android_args = runner_arguments(
            Platform::Android,
            &case,
            Path::new("/tmp/app-release.apk"),
            "emulator-5554",
            Path::new("/tmp/out.log"),
        );
        assert_eq!(
            android_args,
            vec![
                "android",
                "--apk",
                "/tmp/app-release.apk",
                "--package",
                "com.acacia.sample_2d_minimal",
                "--device",
                "emulator-5554",
                "--timeout-secs",
                "180",
                "--log-out",
                "/tmp/out.log",
                "--expect-log",
                "ACACIA_FRAME_TIMING ",
            ]
        );

        let ios_args = runner_arguments(
            Platform::Ios,
            &case,
            Path::new("/tmp/sample-2d-minimal.app"),
            "SIM-UDID-1",
            Path::new("/tmp/ios.log"),
        );
        assert_eq!(
            ios_args,
            vec![
                "ios-sim",
                "--app",
                "/tmp/sample-2d-minimal.app",
                "--bundle-id",
                "com.acacia.sample_2d_minimal",
                "--app-name",
                "sample-2d-minimal",
                "--device",
                "SIM-UDID-1",
                "--timeout-secs",
                "180",
                "--log-out",
                "/tmp/ios.log",
                "--expect-log",
                "ACACIA_FRAME_TIMING ",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_with_fake_target_device_runner_records_all_four_cases_for_android_and_ios() {
        let scratch = tempfile::tempdir().unwrap();
        for (platform, device) in [(Platform::Android, "emulator-5554"), (Platform::Ios, "SIM-UDID-1")] {
            let suite_dir = scratch.path().join(platform.context_label());
            let evidence_dir = scratch.path().join(format!("{}-evidence", platform.context_label()));
            let args_log = scratch.path().join(format!("{}-args.log", platform.context_label()));
            let runner = scratch.path().join(format!("fake-runner-{}", platform.context_label()));
            let sample_line = concat!(
                "I/acacia: ACACIA_FRAME_TIMING median_ns=3500000 ",
                "p90_ns=4100000 interval_ns=16667000 samples=120 warmup=60",
            );
            let script = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' \"$*\" >> \"{}\"\n\
                 log_out=\"\"\n\
                 while [ $# -gt 0 ]; do\n\
                   if [ \"$1\" = \"--log-out\" ]; then\n\
                     log_out=\"$2\"\n\
                     shift 2\n\
                   else\n\
                     shift\n\
                   fi\n\
                 done\n\
                 printf '%s\\n' '{}' > \"$log_out\"\n",
                args_log.display(),
                sample_line
            );
            acacia_process_supervisor::write_executable(&runner, script.as_bytes()).unwrap();

            let mut cases = Vec::new();
            for case in platform.cases() {
                let rel = if platform == Platform::Android {
                    format!("apps/{}/app-release.apk", case.id)
                } else {
                    format!("apps/{}/{}.app", case.id, case.game.sample)
                };
                let artifact = suite_dir.join(&rel);
                fs::create_dir_all(artifact.parent().unwrap()).unwrap();
                fs::write(&artifact, "artifact").unwrap();
                cases.push(PreparedCase {
                    id: case.id.to_owned(),
                    app_name: case.game.sample.to_owned(),
                    identifier: format!("com.acacia.{}", case.game.sample.replace('-', "_")),
                    artifact_rel: rel,
                });
            }
            let suite = PreparedSuite {
                platform: platform.context_label().to_owned(),
                warmup: WARMUP_FRAMES,
                samples: MEASURED_FRAMES,
                cases,
            };
            fs::create_dir_all(&suite_dir).unwrap();
            fs::write(
                suite_dir.join("prepared.json"),
                serde_json::to_vec_pretty(&suite).unwrap(),
            )
            .unwrap();

            let mut recorded = Vec::new();
            run_with(&suite_dir, platform, &runner, device, &evidence_dir, |id, summary| {
                recorded.push((id.to_owned(), summary));
            })
            .unwrap();

            let expected_ids: Vec<&str> = platform.cases().iter().map(|c| c.id).collect();
            let actual_ids: Vec<&str> = recorded.iter().map(|(id, _)| id.as_str()).collect();
            assert_eq!(actual_ids, expected_ids);
            for (_, summary) in &recorded {
                assert_eq!(summary.median_ns, 3_500_000);
                assert_eq!(summary.p90_ns, 4_100_000);
                assert_eq!(summary.interval_ns, 16_667_000);
            }
            let invocations = fs::read_to_string(&args_log).unwrap();
            assert_eq!(invocations.lines().count(), 4);
            assert!(invocations.contains(device));
        }
    }
}
