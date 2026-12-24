//! What decoding AV1 pictures costs on the software decoder and on Vulkan
//! Video on the renderer's device, across indie (720p), AA (1080p), and AAA
//! (2160p) frame sizes.
//!
//! `just bench` drives this example with `prepare ROOT DEST` and `run DEST`;
//! manual runs can pass `CLIP rav1d|vulkan FRAMES ROUNDS`.

#[cfg(any(target_os = "linux", target_os = "windows"))]
mod workload {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use acacia_core::GraphicsBackendPreference;
    use acacia_gpu::GpuDevice;
    use acacia_gpu::test_helpers::{gpu_test_graphics_config, validate_gpu_test_adapter};
    use acacia_video::decode::av1::Av1Backend;
    use acacia_video::decode::registry::{DecodeBackend, DecodeOptions, DecodeRequest};
    use acacia_video::{Demuxer, FileSource, VideoCodec, VideoSource};
    use acacia_video_vulkan::VulkanBackend;

    struct ClipSpec {
        label: &'static str,
        filename: &'static str,
        width: u32,
        height: u32,
    }

    const CLIPS: &[ClipSpec] = &[
        ClipSpec {
            label: "720p",
            filename: "720p.webm",
            width: 1280,
            height: 720,
        },
        ClipSpec {
            label: "1080p",
            filename: "1080p.webm",
            width: 1920,
            height: 1080,
        },
        ClipSpec {
            label: "2160p",
            filename: "2160p.webm",
            width: 3840,
            height: 2160,
        },
    ];

    const BENCH_FRAMES: usize = 30;

    pub(super) fn main() {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        match arguments.as_slice() {
            [action, _, destination] if action == "prepare" => prepare(Path::new(destination)),
            [action, destination] if action == "run" => run_suite(Path::new(destination)),
            [clip, backend, frames, rounds] => {
                let frames: usize = frames.parse().expect("FRAMES is a count");
                let rounds: usize = rounds.parse().expect("ROUNDS is a count");
                run_single(Path::new(clip), backend, frames, rounds);
            }
            _ => panic!("usage: decode_cost prepare ROOT DEST | run DEST | CLIP rav1d|vulkan FRAMES ROUNDS"),
        }
    }

    fn prepare(destination: &Path) {
        assert!(std::env::var_os("ACACIA_BENCH_RUN").is_none());
        fs::create_dir_all(destination).expect("create decode-cost fixture directory");
        for clip in CLIPS {
            let filter = format!("testsrc2=size={}x{}:rate=30:duration=1", clip.width, clip.height);
            let output = destination.join(clip.filename);
            let status = Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    &filter,
                    "-c:v",
                    "libsvtav1",
                    "-preset",
                    "12",
                    "-crf",
                    "40",
                    "-svtav1-params",
                    "lp=4",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&output)
                .status()
                .expect("run ffmpeg to generate AV1 fixture");
            assert!(
                status.success(),
                "prepare {} AV1 fixture failed with {status}",
                clip.label
            );
        }
    }

    fn run_suite(destination: &Path) {
        let device = renderer_device();
        record_context(
            "gpu-adapter",
            &acacia_gpu::test_helpers::GpuFacts::from_device(&device).evidence_line(),
        );
        let rav1d: Arc<dyn DecodeBackend> = Arc::new(Av1Backend);
        let vulkan: Arc<dyn DecodeBackend> = Arc::new(VulkanBackend::new(&device));

        for clip in CLIPS {
            let path = destination.join(clip.filename);
            let source: Arc<dyn VideoSource> = FileSource::open(&path).expect("open prepared clip");
            let request = decode_request(&source);
            for (backend_name, backend) in [("rav1d", &rav1d), ("vulkan", &vulkan)] {
                if let Err(reason) = backend.probe(&request) {
                    panic!("{} declined {}: {reason}", backend.id(), clip.filename);
                }
                let (decoded, wall, cpu) = measure_decode(&**backend, &source, BENCH_FRAMES);
                let wall_ns = per_frame(wall, decoded);
                let cpu_ns = per_frame(cpu, decoded);
                let case = format!("video.decode-cost.{backend_name}.{}", clip.label);
                record_measurement(&case, "nanoseconds", wall_ns);
                println!(
                    "decode-cost backend={} clip={} size={}x{} frames={decoded} \
                     cpu_ns_per_frame={cpu_ns:.0} wall_ns_per_frame={wall_ns:.0}",
                    backend.id(),
                    clip.filename,
                    request.width,
                    request.height,
                );
            }
        }
    }

    fn run_single(clip: &Path, backend_name: &str, frames: usize, rounds: usize) {
        let source: Arc<dyn VideoSource> = FileSource::open(clip).expect("open the clip");
        let request = decode_request(&source);
        let device;
        let backend: Arc<dyn DecodeBackend> = match backend_name {
            "rav1d" => Arc::new(Av1Backend),
            "vulkan" => {
                device = renderer_device();
                Arc::new(VulkanBackend::new(&device))
            }
            other => panic!("unknown backend {other}"),
        };
        if let Err(reason) = backend.probe(&request) {
            panic!("{} declined {}: {reason}", backend.id(), clip.display());
        }
        let clip_name = clip
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| clip.display().to_string());
        for round in 0..rounds {
            let (decoded, wall, cpu) = measure_decode(&*backend, &source, frames);
            println!(
                "decode-cost backend={} clip={} size={}x{} round={round} \
                 frames={decoded} cpu_ns_per_frame={:.0} wall_ns_per_frame={:.0}",
                backend.id(),
                clip_name,
                request.width,
                request.height,
                per_frame(cpu, decoded),
                per_frame(wall, decoded),
            );
        }
    }

    fn measure_decode(
        backend: &dyn DecodeBackend,
        source: &Arc<dyn VideoSource>,
        frames: usize,
    ) -> (usize, Duration, Duration) {
        let mut decoder = backend
            .open(Arc::clone(source), DecodeOptions::default())
            .expect("open the decoder");
        let cpu_start = process_cpu_time();
        let wall_start = Instant::now();
        let mut decoded = 0usize;
        while decoded < frames {
            match decoder.next_frame().expect("decode a picture") {
                Some(frame) => {
                    std::hint::black_box(&frame);
                    decoded += 1;
                }
                None => break,
            }
        }
        let wall = wall_start.elapsed();
        let cpu = process_cpu_time().saturating_sub(cpu_start);
        drop(decoder);
        assert!(decoded > 0, "the clip decoded no picture");
        (decoded, wall, cpu)
    }

    fn decode_request(source: &Arc<dyn VideoSource>) -> DecodeRequest {
        let demuxer = Demuxer::open(Arc::clone(source), Arc::default()).expect("demux the clip");
        let track = demuxer.video();
        DecodeRequest::new(VideoCodec::Av1, demuxer.container().clone(), track.width, track.height)
    }

    fn renderer_device() -> GpuDevice {
        let mut config = gpu_test_graphics_config();
        config.backend = GraphicsBackendPreference::Native;
        GpuDevice::new_with_config(&config)
            .and_then(validate_gpu_test_adapter)
            .expect("a native Vulkan device")
    }

    fn per_frame(total: Duration, frames: usize) -> f64 {
        total.as_secs_f64() * 1e9 / frames as f64
    }

    fn record_measurement(case: &str, metric: &str, value: f64) {
        let Some(path) = std::env::var_os("ACACIA_BENCH_OUTPUT") else {
            return;
        };
        assert!(value.is_finite() && value >= 0.0, "invalid benchmark value");
        append_json_line(
            Path::new(&path),
            &format!(
                "{{\"case\":\"{}\",\"metric\":\"{}\",\"value\":{value}}}",
                escape_json(case),
                escape_json(metric)
            ),
        );
    }

    fn record_context(key: &str, value: &str) {
        let Some(path) = std::env::var_os("ACACIA_BENCH_OUTPUT") else {
            return;
        };
        append_json_line(
            Path::new(&path),
            &format!(
                "{{\"context\":\"{}\",\"value\":\"{}\"}}",
                escape_json(key),
                escape_json(value)
            ),
        );
    }

    fn append_json_line(path: &Path, line: &str) {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open benchmark output");
        writeln!(file, "{line}").expect("append benchmark record");
    }

    fn escape_json(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out
    }

    /// Nanoseconds on CPU summed over every live thread, from the scheduler's
    /// per-task accounting.
    #[cfg(target_os = "linux")]
    fn process_cpu_time() -> Duration {
        let mut total = 0u64;
        for task in fs::read_dir("/proc/self/task").expect("list this process's threads") {
            let path = task.expect("read a thread entry").path().join("schedstat");
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            total += text
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .expect("schedstat starts with nanoseconds on CPU");
        }
        Duration::from_nanos(total)
    }

    #[cfg(not(target_os = "linux"))]
    fn process_cpu_time() -> Duration {
        Duration::ZERO
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn main() {
    workload::main();
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn main() {}
