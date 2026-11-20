use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const CHILD: &str = "pcm::file_recording::crash_tests::recording_crash_child";
const DESTINATION: &str = "ACACIA_RECORDING_CRASH_DESTINATION";
const READY: &str = "RECORDING_CHECKPOINT_READY";

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn killed_recording_worker_leaves_a_decodable_checkpoint_and_unfinished_journal() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("killed.wav");
    let mut child = ChildGuard(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD, "--ignored", "--nocapture"])
            .env(DESTINATION, &path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap(),
    );
    let output = child.0.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if line.unwrap().trim() == READY {
                let _ = sender.send(());
                return;
            }
        }
    });
    receiver.recv_timeout(Duration::from_secs(30)).unwrap();
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    reader.join().unwrap();

    let audio_before = std::fs::read(&path).unwrap();
    let timing_path = AudioFileRecording::timing_path(&path);
    let journal_before = std::fs::read(&timing_path).unwrap();
    let wav = hound::WavReader::open(&path).unwrap();
    let frames = u64::from(wav.duration());
    assert!(frames >= 48_000);
    assert_eq!((wav.spec().sample_rate, wav.spec().channels), (48_000, 2));
    for (sample, actual) in wav.into_samples::<f32>().enumerate() {
        assert_eq!(actual.unwrap(), signal(sample as u64 / 2, sample % 2));
    }
    let mut confirmed = 0;
    for (index, line) in std::str::from_utf8(&journal_before)
        .unwrap()
        .lines()
        .enumerate()
    {
        let event: AudioFileRecordingEvent = serde_json::from_str(line).unwrap();
        match event {
            AudioFileRecordingEvent::Header { format, .. } => {
                assert_eq!(index, 0);
                assert_eq!(format.channels, 2);
            }
            AudioFileRecordingEvent::Frames { file_frame, read } => {
                assert_eq!(file_frame, confirmed);
                assert_eq!(read.source_frame, confirmed + 123);
                assert_eq!(read.dsp_sample, confirmed + 456);
                assert_eq!(read.dsp_sample_rate, 48_000);
                assert_eq!(read.dropped_frames, 0);
                assert!(!read.discontinuous);
                assert_eq!(read.timestamp_source, crate::AudioTimestampSource::Host);
                confirmed += read.frames as u64;
                assert!(confirmed <= frames);
            }
            AudioFileRecordingEvent::Finished { .. } => panic!("killed without finalization"),
        }
    }
    assert_eq!(confirmed, frames);
    assert_eq!(std::fs::read(path).unwrap(), audio_before);
    assert_eq!(std::fs::read(timing_path).unwrap(), journal_before);
}

fn signal(frame: u64, channel: usize) -> f32 {
    let value = (frame % 257) as f32 / 512.0;
    if channel == 0 { value } else { -value }
}

#[test]
#[ignore = "subprocess fixture killed by the recording checkpoint test"]
fn recording_crash_child() {
    let Some(path) = std::env::var_os(DESTINATION) else {
        return;
    };
    let path = Path::new(&path);
    let (mut tap, recording) = start(
        path,
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        Arc::new(crate::DspClock::new(48_000)),
        AudioFileRecordingOptions {
            max_frames: std::env::var("ACACIA_RECORDING_CRASH_MAX_FRAMES")
                .map(|value| value.parse().unwrap())
                .unwrap_or(480_000),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let mut block = [0.0; 960];
    for frame in (0..48_000).step_by(480) {
        for (index, samples) in block.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            for (channel, sample) in samples.iter_mut().enumerate() {
                *sample = signal(frame + index as u64, channel);
            }
        }
        tap.write_stamped(
            &block,
            crate::AudioPcmRead {
                source_frame: frame + 123,
                dsp_sample: frame + 456,
                dsp_sample_rate: 48_000,
                host_time_nanos: 9000 + frame * 1_000_000_000 / 48_000,
                timestamp_source: crate::AudioTimestampSource::Host,
                ..Default::default()
            },
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "worker did not checkpoint");
        assert!(!recording.status().finished);
        if hound::WavReader::open(path).unwrap().duration() == 48_000 {
            let text = std::fs::read_to_string(AudioFileRecording::timing_path(path)).unwrap();
            let confirmed = text
                .lines()
                .filter_map(|line| {
                    match serde_json::from_str::<AudioFileRecordingEvent>(line).ok()? {
                        AudioFileRecordingEvent::Frames { file_frame, read } => {
                            Some(file_frame + read.frames as u64)
                        }
                        _ => None,
                    }
                })
                .next_back();
            if confirmed == Some(48_000) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("{READY}");
    std::io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}
