//! FLAC seek contention with fixture generation outside the timed run.

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::AudioCodec;
use acacia_audio_mixer::stream::worker::{StreamDriver, StreamOpen};

pub const FORMATS: [(u32, u16); 3] = [(48_000, 2), (96_000, 8), (192_000, 8)];

pub struct Measurement {
    pub rate: u32,
    pub channels: u16,
    pub seek: Duration,
    pub callback_gap: Duration,
    pub missing_frames: usize,
}

pub(crate) fn ffmpeg(arguments: &[&str], output: &Path) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "codec fixture generation is forbidden during benchmark execution"
    );
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
        .args(arguments)
        .args(["-threads", "4"])
        .arg(output)
        .output()
        .expect("reference acceptance tests require ffmpeg with libopus");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

pub(crate) fn write_signal(path: &Path, rate: u32, channels: u16) {
    write_signal_with_depth(path, rate, channels, 16);
}

pub(crate) fn write_signal_with_depth(path: &Path, rate: u32, channels: u16, bits: u16) {
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: bits,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for frame in 0..rate * 3 + 137 {
        let time = f64::from(frame) / f64::from(rate);
        let envelope = 0.6 + 0.3 * (std::f64::consts::TAU * 3.0 * time).sin();
        for channel in 0..channels {
            let frequency = 170.0 + 83.0 * f64::from(channel);
            let value = envelope
                * (0.45 * (std::f64::consts::TAU * frequency * time).sin()
                    + 0.15 * (std::f64::consts::TAU * (720.0 * time + 113.0 * time * time)).sin());
            writer
                .write_sample((value * ((1u64 << (bits - 1)) - 1) as f64).round() as i32)
                .unwrap();
        }
    }
    writer.finalize().unwrap();
}

pub fn prepare(directory: &Path) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "codec fixture preparation is forbidden during benchmark execution"
    );
    for (rate, channels) in FORMATS {
        let destination = directory.join(format!("{rate}-{channels}"));
        std::fs::create_dir_all(&destination).expect("create codec fixture directory");
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("anoisesrc=color=pink:sample_rate={rate}:duration=180:seed=57"),
                "-ac",
                &channels.to_string(),
                "-sample_fmt",
                "s16",
                "-c:a",
                "flac",
            ],
            &destination.join("long.flac"),
        );
        write_signal(&destination.join("steady.wav"), 48_000, 2);
    }
}

pub fn execute(directory: &Path, timed: bool) -> Vec<Measurement> {
    FORMATS
        .into_iter()
        .map(|(rate, channels)| measure(directory, rate, channels, timed))
        .collect()
}

fn measure(directory: &Path, rate: u32, channels: u16, timed: bool) -> Measurement {
    let directory = directory.join(format!("{rate}-{channels}"));
    let long_clip = directory.join("long.flac");
    let steady_clip = directory.join("steady.wav");
    assert!(
        long_clip.is_file() && steady_clip.is_file(),
        "codec fixtures are not prepared"
    );
    let diagnostics = acacia_audio_mixer::mixer::diagnostics::AudioDiagnostics::default();
    let (_reclaim_tx, reclaim_rx) = acacia_audio_mixer::mixer::reclaim::reclaim_channel(
        2,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let driver = StreamDriver::new(
        2,
        diagnostics.clone(),
        reclaim_rx,
        std::sync::Arc::new(acacia_audio_mixer::clock::DspClock::new(48_000)),
        acacia_audio_mixer::mixer::RenderLimits::new(512, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (steady, _) = driver
        .open(StreamOpen {
            memory: acacia_audio_core::AudioMemory::default(),
            source: StreamSource::Path(steady_clip.into()),
            codec: AudioCodec::Wav,
            source_rate: 48_000,
            channels: 2,
            buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
                ring_ms: 1_500,
                decode_frames: 1024,
                ..Default::default()
            },
            start_frame: 0,
            looping: true,
            loop_region: None,
            total_frames: 144_137,
        })
        .unwrap();
    let monitor = steady.monitor();
    let mut reader = steady.claim();

    crate::workloads::wait::wait_until(
        "steady stream did not fill",
        Some(LARGE_CODEC_SEEK_PATIENCE),
        || (monitor.buffered_frames() >= 36_000).then_some(()),
    );
    let started = timed.then(Instant::now);
    let deadline = Instant::now() + LARGE_CODEC_SEEK_PATIENCE;
    let (seeked, _) = driver
        .open(StreamOpen {
            memory: acacia_audio_core::AudioMemory::default(),
            source: StreamSource::Path(long_clip.into()),
            codec: AudioCodec::Flac,
            source_rate: rate,
            channels,
            buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
                ring_ms: 1_500,
                decode_frames: 1024,
                ..Default::default()
            },
            start_frame: 175 * u64::from(rate),
            looping: false,
            loop_region: None,
            total_frames: 180 * u64::from(rate),
        })
        .unwrap();
    let seek_monitor = seeked.monitor();
    let quantum = Duration::from_secs_f64(512.0 / 48_000.0);
    let mut next_callback = started;
    let mut last_callback = started;
    let mut output = [0.0; 1024];
    let mut missing = 0;
    let mut max_gap = Duration::ZERO;
    while seek_monitor.buffered_frames() < (u64::from(rate) * 375 / 1000) as usize {
        assert!(Instant::now() < deadline, "seek did not finish");
        if !timed {
            crate::workloads::wait::wait_until(
                "steady PCM did not progress",
                Some(deadline.saturating_duration_since(Instant::now())),
                || (monitor.buffered_frames() >= 512).then_some(()),
            );
        }
        if let Some(last) = last_callback {
            let now = Instant::now();
            max_gap = max_gap.max(now.duration_since(last));
            last_callback = Some(now);
        }
        let read = reader.read_interleaved(&mut output, 512);
        missing += 512 - read.frames_read;
        assert!(
            output[..read.frames_read * 2]
                .iter()
                .all(|sample| sample.is_finite())
        );
        if !timed {
            assert_eq!(read.frames_read, 512);
        }
        if let Some(next) = next_callback.as_mut() {
            *next += quantum;
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let seek = started.map_or(Duration::ZERO, |started| started.elapsed());
    assert_eq!(diagnostics.snapshot().voices_rejected, 0);
    println!(
        "FLAC_SEEK rate={rate} channels={channels} timed={timed} duration_ms={:.2} missing_frames={missing} max_consumer_gap_ms={:.2} reserve_ms=750",
        seek.as_secs_f64() * 1000.0,
        max_gap.as_secs_f64() * 1000.0
    );
    drop(reader);
    drop(monitor);
    drop(seek_monitor);
    drop(seeked);
    drop(driver);
    Measurement {
        rate,
        channels,
        seek,
        callback_gap: max_gap,
        missing_frames: missing,
    }
}

const LARGE_CODEC_SEEK_PATIENCE: std::time::Duration = std::time::Duration::from_secs(45);
