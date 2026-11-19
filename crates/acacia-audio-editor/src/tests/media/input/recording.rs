//! Recording the input to a file through the session, whose worker writes a real
//! WAV: which file, how many samples, and what becomes of the take however it
//! ends. A write that fails is the one ending no test can bring about.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioCaptureFormat, AudioFileRecording, AudioFileRecordingOptions, AudioFileRecordingStatus,
    AudioInputOptions, AudioInputPermission,
};
use tempfile::TempDir;

use super::super::rig::InputCommand;
use super::{Bench, InputForm, bench, lines};
use crate::media::worker::Rig;

const OPTIONS: AudioFileRecordingOptions = AudioFileRecordingOptions {
    format: AudioCaptureFormat::Int16,
    buffer_ms: 500,
    max_frames: 96_000,
};

/// The samples in the file, by its header. `OPTIONS` writes 16 bits of one channel.
fn samples_in(file: &Path) -> u64 {
    let bytes = fs::read(file).unwrap();
    let chunk = bytes.windows(4).position(|name| name == b"data").unwrap();
    let size: [u8; 4] = bytes[chunk + 4..chunk + 8].try_into().unwrap();
    u64::from(u32::from_le_bytes(size)) / 2
}

struct Booth {
    bench: Bench,
    dir: TempDir,
    file: PathBuf,
}

impl Booth {
    /// A capture running, and the file a recording of it would write.
    fn new() -> Self {
        let mut bench = bench(AudioInputPermission::Granted);
        bench.start(AudioInputOptions::default());
        assert!(bench.rig.status().capture.is_some());
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("take.wav");
        Self { bench, dir, file }
    }

    fn record(&mut self) {
        self.record_with(OPTIONS);
    }

    fn record_with(&mut self, options: AudioFileRecordingOptions) {
        self.bench.rig.handle(InputCommand::Record {
            file: self.file.clone(),
            name: "voice".to_owned(),
            options,
        });
    }

    fn speak(&self, frames: usize) {
        self.bench.microphone.speak(&vec![0.25; frames]);
    }

    /// Run frames until the runtime's worker has written `frames`.
    fn until_written(&mut self, frames: u64) -> AudioFileRecordingStatus {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.bench.rig.tick();
            let status = self.bench.rig.status();
            let recording = status.recording.expect("the recording ended early");
            if recording.frames == frames {
                return recording;
            }
            assert!(Instant::now() < deadline, "{recording:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn assert_nothing_on_disk(&self) {
        assert_eq!(fs::read_dir(self.dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn recording_needs_a_capture_to_record() {
    let mut bench = bench(AudioInputPermission::Granted);
    let dir = TempDir::new().unwrap();
    bench.rig.handle(InputCommand::Record {
        file: dir.path().join("take.wav"),
        name: "take".to_owned(),
        options: OPTIONS,
    });
    assert!(
        bench
            .rig
            .status()
            .message
            .contains("Start the capture first")
    );
    assert_eq!(bench.rig.status().recording, None);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_recording_writes_the_chosen_file_and_shows_its_counters() {
    let mut booth = Booth::new();
    booth.record();
    assert!(booth.file.exists());
    assert!(AudioFileRecording::timing_path(&booth.file).exists());

    booth.record();
    assert!(booth.bench.rig.status().message.contains("already running"));

    booth.speak(480);
    let written = booth.until_written(480);
    assert_eq!(written.max_frames, 96_000);
    let mut status = booth.bench.rig.status();
    let shown = lines(&status, &InputForm::default(), "");
    let state = shown.iter().find(|(key, _)| *key == "input-record-state");
    assert_eq!(
        state.unwrap().1,
        "Recording: 480 of at most 96000 frames. Dropped: 0 frames, 0 from the queue, 0 breaks."
    );

    // A worker that keeps up drops nothing, so these are set by hand.
    let recording = status.recording.as_mut().unwrap();
    recording.dropped_frames = 3;
    recording.queue_dropped_frames = 2;
    recording.discontinuities = 1;
    let shown = lines(&status, &InputForm::default(), "");
    let state = shown.iter().find(|(key, _)| *key == "input-record-state");
    assert_eq!(
        state.unwrap().1,
        "Recording: 480 of at most 96000 frames. Dropped: 3 frames, 2 from the queue, 1 breaks."
    );
}

#[test]
fn stopping_hands_over_the_take_and_the_next_is_a_new_one() {
    let mut booth = Booth::new();
    booth.record();
    booth.speak(4_800);

    booth.bench.rig.handle(InputCommand::StopRecording);

    let status = booth.bench.rig.status();
    let take = status.finished.unwrap();
    assert_eq!((take.serial, take.name.as_str()), (1, "voice"));
    assert_eq!((take.frames, take.dropped_frames), (4_800, 0));
    assert_eq!(take.file, booth.file);
    assert_eq!(status.recording, None);
    assert!(status.capture.is_some(), "the capture goes on");
    assert_eq!(samples_in(&booth.file), 4_800);

    booth.file = booth.dir.path().join("second.wav");
    booth.record();
    booth.speak(480);
    booth.bench.rig.handle(InputCommand::StopRecording);
    let take = booth.bench.rig.status().finished.unwrap();
    assert_eq!((take.serial, take.frames), (2, 480));
    assert_eq!(samples_in(&booth.file), 480);
}

#[test]
fn losing_the_device_keeps_what_was_recorded() {
    let mut booth = Booth::new();
    booth.record();
    booth.speak(960);
    booth.bench.microphone.lose("unplugged");

    booth.bench.rig.tick();

    let status = booth.bench.rig.status();
    assert_eq!(status.capture, None);
    assert_eq!(status.recording, None);
    assert!(status.message.contains("unplugged"));
    assert_eq!(status.finished.unwrap().frames, 960);
    assert_eq!(samples_in(&booth.file), 960);
}

#[test]
fn stopping_the_capture_or_the_game_starting_keeps_it_too() {
    let mut booth = Booth::new();
    booth.record();
    booth.speak(100);
    booth.bench.rig.handle(InputCommand::Stop);
    assert_eq!(booth.bench.rig.status().finished.unwrap().frames, 100);
    assert_eq!(samples_in(&booth.file), 100);

    let mut booth = Booth::new();
    booth.record();
    booth.speak(200);
    booth.bench.playing.store(true, Ordering::Release);
    booth.bench.rig.tick();
    let status = booth.bench.rig.status();
    assert_eq!(status.capture, None);
    assert_eq!(status.finished.unwrap().frames, 200);
    assert_eq!(samples_in(&booth.file), 200);
}

#[test]
fn cancelling_removes_the_file_and_its_timing_notes() {
    let mut booth = Booth::new();
    booth.record();
    booth.speak(960);

    booth.bench.rig.handle(InputCommand::CancelRecording);

    let status = booth.bench.rig.status();
    assert_eq!(status.finished, None);
    assert_eq!(status.recording, None);
    assert!(status.capture.is_some(), "the capture goes on");
    assert!(status.message.contains("Nothing was kept"));
    booth.assert_nothing_on_disk();
}

/// The take is real, and only its ending is told: a full disk cannot be arranged.
#[test]
fn a_recording_whose_write_failed_says_so_and_keeps_nothing() {
    let mut booth = Booth::new();
    booth.record();
    booth.speak(960);

    booth
        .bench
        .rig
        .finish_recording_with_error("the disk is full");

    let status = booth.bench.rig.status();
    assert_eq!((status.finished, status.recording), (None, None));
    assert!(status.message.contains("the disk is full"));
    assert!(status.message.contains("Nothing was kept"));
    booth.assert_nothing_on_disk();
}

#[test]
fn the_frame_limit_ends_the_recording_and_keeps_it() {
    let mut booth = Booth::new();
    booth.record_with(AudioFileRecordingOptions {
        max_frames: 960,
        ..OPTIONS
    });
    booth.speak(960);

    let deadline = Instant::now() + Duration::from_secs(10);
    while booth.bench.rig.status().recording.is_some() {
        assert!(Instant::now() < deadline);
        booth.bench.rig.tick();
        std::thread::sleep(Duration::from_millis(1));
    }

    let status = booth.bench.rig.status();
    assert!(status.message.contains("limit of 960 frames"));
    assert_eq!(status.finished.unwrap().frames, 960);
    assert_eq!(samples_in(&booth.file), 960);
}

#[test]
fn a_recording_refused_at_the_start_says_why() {
    let mut booth = Booth::new();
    fs::write(&booth.file, b"an earlier take").unwrap();
    booth.record();
    let status = booth.bench.rig.status();
    assert!(status.message.starts_with("The recording cannot start:"));
    assert_eq!(status.recording, None);
    assert_eq!(fs::read(&booth.file).unwrap(), b"an earlier take");
}

#[test]
fn closing_the_window_gives_up_a_running_recording() {
    let booth = Booth::new();
    let Booth { bench, dir, file } = booth;
    let mut rig = bench.rig;
    rig.handle(InputCommand::Record {
        file: file.clone(),
        name: "voice".to_owned(),
        options: OPTIONS,
    });
    assert!(file.exists());

    drop(rig);

    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
