//! Recording the input to a file, against the stand-in microphone: which file,
//! which options, and what becomes of the take however it ends.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use acacia_audio::{
    AudioCaptureFormat, AudioError, AudioFileRecording, AudioFileRecordingOptions,
    AudioFileRecordingStatus, AudioInputOptions, AudioInputPermission,
};
use tempfile::TempDir;

use super::super::backend::InputRecording;
use super::super::rig::InputCommand;
use super::{Bench, InputForm, Microphone, Script, bench, lines};
use crate::media::worker::Rig;

#[derive(Default)]
pub(super) struct ScriptedTake {
    refuse: bool,
    started: Vec<(PathBuf, AudioFileRecordingOptions)>,
    status: AudioFileRecordingStatus,
    closed: usize,
}

struct Scripted(Rc<RefCell<Script>>);

impl InputRecording for Scripted {
    fn status(&self) -> AudioFileRecordingStatus {
        self.0.borrow().take.status.clone()
    }

    fn finish(self: Box<Self>) -> AudioFileRecordingStatus {
        let mut script = self.0.borrow_mut();
        script.take.closed += 1;
        script.take.status.finished = true;
        script.take.status.clone()
    }
}

pub(super) fn record(
    microphone: &Microphone,
    file: &Path,
    options: AudioFileRecordingOptions,
) -> Result<Box<dyn InputRecording>, AudioError> {
    let mut script = microphone.0.borrow_mut();
    if script.take.refuse {
        return Err(AudioError::InvalidParameter {
            name: "path",
            reason: "already exists",
        });
    }
    script.take.started.push((file.to_owned(), options));
    Ok(Box::new(Scripted(microphone.0.clone())))
}

const OPTIONS: AudioFileRecordingOptions = AudioFileRecordingOptions {
    format: AudioCaptureFormat::Int16,
    buffer_ms: 500,
    max_frames: 96_000,
};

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
        self.bench.rig.handle(InputCommand::Record {
            file: self.file.clone(),
            name: "voice".to_owned(),
            options: OPTIONS,
        });
    }

    /// As the runtime would have written by now: the file and its timing notes.
    fn write(&self, frames: u64) {
        fs::write(&self.file, b"RIFF").unwrap();
        fs::write(AudioFileRecording::timing_path(&self.file), b"{}").unwrap();
        self.script(|script| script.take.status.frames = frames);
    }

    fn script(&self, change: impl FnOnce(&mut Script)) {
        change(&mut self.bench.microphone.0.borrow_mut());
    }

    fn assert_nothing_on_disk(&self) {
        assert_eq!(fs::read_dir(self.dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn recording_needs_a_capture_to_record() {
    let mut bench = bench(AudioInputPermission::Granted);
    bench.rig.handle(InputCommand::Record {
        file: PathBuf::from("take.wav"),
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
    assert!(bench.microphone.0.borrow().take.started.is_empty());
}

#[test]
fn a_recording_writes_the_chosen_file_and_shows_its_counters() {
    let mut booth = Booth::new();
    booth.record();
    assert_eq!(
        booth.bench.microphone.0.borrow().take.started,
        [(booth.file.clone(), OPTIONS)]
    );

    booth.record();
    assert!(booth.bench.rig.status().message.contains("already running"));
    assert_eq!(booth.bench.microphone.0.borrow().take.started.len(), 1);

    booth.script(|script| {
        script.take.status = AudioFileRecordingStatus {
            frames: 480,
            max_frames: 96_000,
            dropped_frames: 3,
            queue_dropped_frames: 2,
            discontinuities: 1,
            ..AudioFileRecordingStatus::default()
        };
    });
    let status = booth.bench.rig.status();
    assert_eq!(status.recording.as_ref().unwrap().frames, 480);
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
    booth.write(4_800);
    booth.script(|script| script.take.status.dropped_frames = 2);

    booth.bench.rig.handle(InputCommand::StopRecording);

    let status = booth.bench.rig.status();
    let take = status.finished.unwrap();
    assert_eq!((take.serial, take.name.as_str()), (1, "voice"));
    assert_eq!((take.frames, take.dropped_frames), (4_800, 2));
    assert_eq!(take.file, booth.file);
    assert_eq!(status.recording, None);
    assert!(status.capture.is_some(), "the capture goes on");
    assert_eq!(booth.bench.microphone.0.borrow().take.closed, 1);
    assert!(booth.file.exists());

    booth.record();
    booth.bench.rig.handle(InputCommand::StopRecording);
    assert_eq!(booth.bench.rig.status().finished.unwrap().serial, 2);
}

#[test]
fn losing_the_device_keeps_what_was_recorded() {
    let mut booth = Booth::new();
    booth.record();
    booth.write(960);
    booth.script(|script| script.lost = Some("unplugged".to_owned()));

    booth.bench.rig.tick();

    let status = booth.bench.rig.status();
    assert_eq!(status.capture, None);
    assert_eq!(status.recording, None);
    assert!(status.message.contains("unplugged"));
    assert_eq!(status.finished.unwrap().frames, 960);
    assert!(booth.file.exists());
}

#[test]
fn stopping_the_capture_or_the_game_starting_keeps_it_too() {
    let mut booth = Booth::new();
    booth.record();
    booth.write(100);
    booth.bench.rig.handle(InputCommand::Stop);
    assert_eq!(booth.bench.rig.status().finished.unwrap().frames, 100);

    let mut booth = Booth::new();
    booth.record();
    booth.write(200);
    booth.bench.playing.store(true, Ordering::Release);
    booth.bench.rig.tick();
    let status = booth.bench.rig.status();
    assert_eq!(status.capture, None);
    assert_eq!(status.finished.unwrap().frames, 200);
}

#[test]
fn cancelling_removes_the_file_and_its_timing_notes() {
    let mut booth = Booth::new();
    booth.record();
    booth.write(960);

    booth.bench.rig.handle(InputCommand::CancelRecording);

    let status = booth.bench.rig.status();
    assert_eq!(status.finished, None);
    assert_eq!(status.recording, None);
    assert!(status.capture.is_some(), "the capture goes on");
    assert!(status.message.contains("Nothing was kept"));
    assert_eq!(booth.bench.microphone.0.borrow().take.closed, 1);
    booth.assert_nothing_on_disk();
}

#[test]
fn a_recording_whose_write_failed_says_so_and_keeps_nothing() {
    let mut booth = Booth::new();
    booth.record();
    booth.write(960);
    booth.script(|script| {
        script.take.status.finished = true;
        script.take.status.error = Some("the disk is full".to_owned());
    });

    booth.bench.rig.tick();

    let status = booth.bench.rig.status();
    assert_eq!((status.finished, status.recording), (None, None));
    assert!(status.message.contains("the disk is full"));
    assert!(status.message.contains("Nothing was kept"));
    booth.assert_nothing_on_disk();
}

#[test]
fn the_frame_limit_ends_the_recording_and_keeps_it() {
    let mut booth = Booth::new();
    booth.record();
    booth.write(96_000);
    booth.script(|script| {
        script.take.status.finished = true;
        script.take.status.limit_reached = true;
        script.take.status.max_frames = 96_000;
    });

    booth.bench.rig.tick();

    let status = booth.bench.rig.status();
    assert!(status.message.contains("limit of 96000 frames"));
    assert_eq!(status.finished.unwrap().frames, 96_000);
}

#[test]
fn a_recording_refused_at_the_start_says_why() {
    let mut booth = Booth::new();
    booth.script(|script| script.take.refuse = true);
    booth.record();
    let status = booth.bench.rig.status();
    assert!(status.message.starts_with("The recording cannot start:"));
    assert_eq!(status.recording, None);
}

#[test]
fn closing_the_window_gives_up_a_running_recording() {
    let booth = Booth::new();
    let Booth { bench, dir, file } = booth;
    let microphone = bench.microphone.clone();
    let mut rig = bench.rig;
    rig.handle(InputCommand::Record {
        file: file.clone(),
        name: "voice".to_owned(),
        options: OPTIONS,
    });
    fs::write(&file, b"RIFF").unwrap();

    drop(rig);

    assert_eq!(microphone.0.borrow().take.closed, 1);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
