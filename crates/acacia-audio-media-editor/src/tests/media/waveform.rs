use std::time::Duration;

use acacia_audio::{AudioCodec, AudioError};

use super::*;

const PATIENCE: Duration = Duration::from_secs(20);
/// 16-bit samples read back this close to what was written.
const CLOSE: f32 = 0.0001;

fn wav(channels: u16, samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&48_000u32.to_le_bytes());
    bytes.extend_from_slice(&(48_000 * u32::from(channels) * 2).to_le_bytes());
    bytes.extend_from_slice(&(channels * 2).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

/// Samples that do not repeat for any window a test looks through.
fn pcm(count: usize) -> Vec<i16> {
    (0..count as u64)
        .map(|index| {
            let mixed = index.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
            (mixed >> 48) as u16 as i16
        })
        .collect()
}

fn read(sample: i16) -> f32 {
    f32::from(sample) / 32_768.0
}

/// The true `[low, high]` of some samples.
fn extent(samples: impl Iterator<Item = i16> + Clone) -> [f32; 2] {
    [read(samples.clone().min().unwrap()), read(samples.max().unwrap())]
}

fn assert_close(actual: [f32; 2], expected: [f32; 2], what: &str) {
    assert!(
        (actual[0] - expected[0]).abs() < CLOSE && (actual[1] - expected[1]).abs() < CLOSE,
        "{what}: {actual:?} is not {expected:?}"
    );
}

fn decoded(channels: u16, samples: &[i16]) -> Peaks {
    let bytes = wav(channels, samples);
    let mut decoder = open_bytes(AudioCodec::Wav, &bytes).unwrap();
    compute(decoder.as_mut(), &AtomicBool::new(false)).unwrap().unwrap()
}

#[test]
fn peaks_match_the_samples_of_each_channel() {
    let samples = pcm(2 * 1_000);
    let peaks = decoded(2, &samples);
    assert_eq!(peaks.frames(), 1_000);
    assert_eq!(peaks.channels(), 2);
    assert_eq!(peaks.sample_rate(), 48_000);

    let channel = |channel: usize, frames: Range<usize>| {
        samples[frames.start * 2..frames.end * 2]
            .iter()
            .skip(channel)
            .step_by(2)
            .copied()
            .collect::<Vec<_>>()
    };
    for which in 0..2 {
        // One column a bucket: what was written, bucket by bucket.
        let columns = peaks.view(which, 0..640, 10);
        for (column, seen) in columns.iter().enumerate() {
            let expected = channel(which, column * 64..(column + 1) * 64);
            assert_close(
                *seen,
                extent(expected.iter().copied()),
                &format!("channel {which}, bucket {column}"),
            );
        }
        // One column across the clip, the last bucket being a short one.
        let whole = channel(which, 0..1_000);
        assert_close(
            peaks.view(which, 0..1_000, 1)[0],
            extent(whole.iter().copied()),
            "the whole channel",
        );
    }
    assert_ne!(
        peaks.view(0, 0..1_000, 10),
        peaks.view(1, 0..1_000, 10),
        "The channels are told apart"
    );
}

#[test]
fn a_long_clip_keeps_its_peaks_as_its_buckets_grow() {
    let frames = MAX_BUCKETS * 64 + 1_000;
    let samples = pcm(frames);
    let floats: Vec<f32> = samples.iter().copied().map(read).collect();
    let mut peaks = Peaks::new(48_000, 1);
    // In uneven pieces, the way a decoder hands them over.
    for piece in floats.chunks(CHUNK_FRAMES - 7) {
        peaks.add(piece);
    }
    assert_eq!(peaks.frames(), frames as u64);
    assert_eq!(peaks.bucket_frames, 128);
    assert!(peaks.bucket_count() <= MAX_BUCKETS);

    for bucket in [0, 1, 777, MAX_BUCKETS / 2] {
        let span = bucket * 128..(bucket + 1) * 128;
        assert_close(
            peaks.view(0, span.start as u64..span.end as u64, 1)[0],
            extent(samples[span.clone()].iter().copied()),
            &format!("bucket {bucket}"),
        );
    }
}

#[test]
fn growing_buckets_keep_each_channels_own_peaks() {
    // Only the right channel sounds, and only in the second bucket, which the
    // first merge folds into the first.
    let frames = MAX_BUCKETS * 64 + 1;
    let mut peaks = Peaks::new(48_000, 2);
    let mut frame = 0;
    while frame < frames {
        let piece: Vec<f32> = (frame..(frame + 64).min(frames))
            .flat_map(|at| [0.0, if (64..128).contains(&at) { 0.75 } else { 0.0 }])
            .collect();
        peaks.add(&piece);
        frame += 64;
    }
    assert_eq!(peaks.bucket_frames, 128);
    assert_eq!(peaks.view(0, 0..128, 1), [[0.0, 0.0]]);
    assert_eq!(peaks.view(1, 0..128, 1), [[0.0, 0.75]]);
    assert_eq!(peaks.view(1, 128..256, 1), [[0.0, 0.0]]);
}

#[test]
fn a_view_past_the_end_reads_as_silence() {
    let peaks = decoded(1, &pcm(64));
    let columns = peaks.view(0, 0..128, 2);
    assert_ne!(columns[0], [0.0, 0.0]);
    assert_eq!(columns[1], [0.0, 0.0]);
    assert_eq!(peaks.view(0, 0..0, 3).len(), 3, "An empty view still has columns");
}

/// A decoder with no end, which cancels the job after handing over `after`
/// chunks.
struct Endless {
    cancel: Arc<AtomicBool>,
    after: usize,
    handed: usize,
}

impl AudioDecoder for Endless {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        output[..max_frames].fill(0.25);
        self.handed += 1;
        if self.handed == self.after {
            self.cancel.store(true, Ordering::Release);
        }
        Ok(max_frames)
    }

    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        Ok(sample_position)
    }

    fn total_frames(&self) -> Option<u64> {
        None
    }

    fn sample_rate(&self) -> u32 {
        48_000
    }

    fn channels(&self) -> u16 {
        1
    }
}

#[test]
fn cancelling_stops_the_work_part_way_and_gives_nothing() {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut decoder = Endless {
        cancel: cancel.clone(),
        after: 3,
        handed: 0,
    };
    assert!(matches!(compute(&mut decoder, &cancel), Ok(None)));
    assert_eq!(decoder.handed, 3, "No chunk is decoded after the cancel");
}

fn finish(waveforms: &mut Waveforms) -> Result<Arc<Peaks>, WaveformError> {
    waveforms
        .job
        .as_ref()
        .unwrap()
        .stopped
        .as_ref()
        .unwrap()
        .recv_timeout(PATIENCE)
        .expect("The waveform never came");
    waveforms.poll().expect("finished waveform supplied no result")
}

fn wait_for_job_release(stopped: std::sync::mpsc::Receiver<()>) {
    stopped
        .recv_timeout(PATIENCE)
        .expect("retired waveform job did not finish");
}

fn cached(waveforms: &Waveforms) -> usize {
    waveforms.cache.lock().unwrap().clips.len()
}

#[test]
fn the_cache_follows_the_content_of_the_file() {
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join("clip.wav");
    let first = pcm(4_000);
    let second: Vec<i16> = first.iter().map(|sample| sample / 2).collect();
    std::fs::write(&file, wav(1, &first)).unwrap();

    let mut waveforms = Waveforms::default();
    waveforms.request(&file).unwrap();
    let original = finish(&mut waveforms).unwrap();
    assert_close(
        original.view(0, 0..4_000, 1)[0],
        extent(first.iter().copied()),
        "the first import",
    );

    waveforms.request(&file).unwrap();
    assert!(
        Arc::ptr_eq(&original, &finish(&mut waveforms).unwrap()),
        "The same content is not worked out again"
    );

    // Reimported with other bytes: the old peaks no longer answer.
    std::fs::write(&file, wav(1, &second)).unwrap();
    waveforms.request(&file).unwrap();
    let reimported = finish(&mut waveforms).unwrap();
    assert!(!Arc::ptr_eq(&original, &reimported));
    assert_close(
        reimported.view(0, 0..4_000, 1)[0],
        extent(second.iter().copied()),
        "the second import",
    );
    assert_eq!(cached(&waveforms), 2);

    // Reimported back to what it was, it is the content that counts.
    std::fs::write(&file, wav(1, &first)).unwrap();
    waveforms.request(&file).unwrap();
    assert!(Arc::ptr_eq(&original, &finish(&mut waveforms).unwrap()));
}

#[test]
fn a_cancelled_waveform_stays_discarded() {
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join("clip.wav");
    std::fs::write(&file, wav(1, &pcm(48_000))).unwrap();

    let mut waveforms = Waveforms::default();
    waveforms.request(&file).unwrap();
    let retired = waveforms.job.as_mut().unwrap().stopped.take().unwrap();
    waveforms.cancel();
    wait_for_job_release(retired);
    assert!(waveforms.poll().is_none());
    assert_eq!(cached(&waveforms), 0);
}

#[test]
fn a_newer_request_replaces_the_one_before() {
    let project = tempfile::tempdir().unwrap();
    let (older, newer) = (project.path().join("a.wav"), project.path().join("b.wav"));
    let samples = pcm(8_000);
    std::fs::write(&older, wav(1, &samples[..4_000])).unwrap();
    std::fs::write(&newer, wav(1, &samples)).unwrap();

    let mut waveforms = Waveforms::default();
    waveforms.request(&older).unwrap();
    let retired = waveforms.job.as_mut().unwrap().stopped.take().unwrap();
    waveforms.request(&newer).unwrap();
    let peaks = finish(&mut waveforms).unwrap();
    assert_eq!(peaks.frames(), 8_000);
    wait_for_job_release(retired);
    assert!(waveforms.poll().is_none(), "Nothing else comes later");
    assert_eq!(cached(&waveforms), 1, "The replaced job left nothing");
}

#[test]
fn a_file_that_will_not_decode_says_so() {
    let project = tempfile::tempdir().unwrap();
    let broken = project.path().join("broken.wav");
    std::fs::write(&broken, b"not a sound file").unwrap();
    let mut waveforms = Waveforms::default();
    waveforms.request(&broken).unwrap();
    let error = finish(&mut waveforms).unwrap_err();
    assert!(
        matches!(error, WaveformError::OpenDecoder { ref path, .. } if path == &broken),
        "{error}"
    );
    assert!(error.to_string().contains("broken.wav"), "{error}");

    let gone = project.path().join("gone.wav");
    waveforms.request(&gone).unwrap();
    let error = finish(&mut waveforms).unwrap_err();
    assert!(
        matches!(error, WaveformError::ReadFile { ref path, .. } if path == &gone),
        "{error}"
    );
    assert!(error.to_string().contains("gone.wav"), "{error}");
    assert_eq!(cached(&waveforms), 0);
}

#[test]
fn the_cache_lets_go_of_the_oldest_clip() {
    let mut cache = PeaksCache::default();
    let id = |digest| ContentId { length: 1, digest };
    for digest in 0..=CACHED_CLIPS as u64 {
        cache.insert(id(digest), Arc::new(Peaks::new(48_000, 1)));
    }
    assert_eq!(cache.clips.len(), CACHED_CLIPS);
    assert!(cache.get(id(0)).is_none());
    assert!(cache.get(id(1)).is_some());
    assert!(cache.get(id(CACHED_CLIPS as u64)).is_some());
}

fn stereo_view(frames: u64) -> (Peaks, WaveformView) {
    let mut peaks = Peaks::new(48_000, 2);
    peaks.add(&vec![0.0; frames as usize * 2]);
    let view = WaveformView::of(&peaks);
    (peaks, view)
}

#[test]
fn zooming_and_scrolling_stay_inside_the_clip() {
    let (_, mut view) = stereo_view(64_000);
    assert_eq!(view.shown(), 0..64_000);
    view.zoom_in();
    assert_eq!(view.shown(), 16_000..48_000, "Around the middle");
    view.scroll(false);
    assert_eq!(view.shown(), 0..32_000);
    view.scroll(false);
    assert_eq!(view.shown(), 0..32_000, "Not before the start");
    view.scroll(true);
    view.scroll(true);
    view.scroll(true);
    assert_eq!(view.shown(), 32_000..64_000, "Not past the end");
    view.zoom_out();
    assert_eq!(view.shown(), 0..64_000);
    view.zoom_out();
    assert_eq!(view.shown(), 0..64_000, "Not wider than the clip");

    for _ in 0..32 {
        view.zoom_in();
    }
    let span = view.shown().end - view.shown().start;
    assert_eq!(span, MIN_SHOWN_FRAMES, "Not narrower than a few buckets");
    view.fit();
    assert_eq!(view.shown(), 0..64_000);

    let (_, mut tiny) = stereo_view(10);
    tiny.zoom_in();
    assert_eq!(tiny.shown(), 0..10, "A clip shorter than that shows whole");
}

#[test]
fn new_peaks_of_the_same_shape_keep_the_view_and_another_shape_shows_whole() {
    let (peaks, mut view) = stereo_view(64_000);
    view.zoom_in();
    view.next_channel();
    let kept = view.clone();

    // Reimported with the same length and channels: where the author looked stays.
    let (same, _) = stereo_view(64_000);
    view.follow(&same);
    assert_eq!(view, kept);
    view.follow(&peaks);
    assert_eq!(view, kept);

    // Fewer channels, same length.
    let mut mono = Peaks::new(48_000, 1);
    mono.add(&vec![0.0; 64_000]);
    view.follow(&mono);
    assert_eq!(view, WaveformView::of(&mono));
    assert_eq!(view.channels_shown(), 0..1);

    // Another length, same channels.
    view = kept.clone();
    let (longer, _) = stereo_view(96_000);
    view.follow(&longer);
    assert_eq!(view.shown(), 0..96_000);
    assert_eq!(view.channels_shown(), 0..2);
}

#[test]
fn channels_show_together_and_alone() {
    let (_, mut view) = stereo_view(64);
    assert_eq!(view.channels_shown(), 0..2);
    assert_eq!(view.channel_label(), "All Channels");
    view.next_channel();
    assert_eq!(view.channels_shown(), 0..1);
    assert_eq!(view.channel_label(), "Channel 1");
    view.next_channel();
    assert_eq!(view.channels_shown(), 1..2);
    view.next_channel();
    assert_eq!(view.channels_shown(), 0..2);

    let mut mono = Peaks::new(48_000, 1);
    mono.add(&[0.5; 64]);
    let mut view = WaveformView::of(&mono);
    view.next_channel();
    assert_eq!(view.channels_shown(), 0..1);
    assert_eq!(view.channel_label(), "All Channels", "One channel is all of them");
}

#[test]
fn the_paths_draw_what_the_view_shows() {
    let mut peaks = Peaks::new(48_000, 2);
    // The left channel reaches both rails, the right half way up and is silent.
    for _ in 0..32 {
        peaks.add(&[1.0, 0.5]);
        peaks.add(&[-1.0, 0.0]);
    }
    let mut view = WaveformView::of(&peaks);
    assert_eq!(
        view.wave_path(&peaks, 1.0, 40.0),
        "M 0 0.0 L 0 20.0 M 0 25.0 L 0 30.5 ",
        "Each channel in its own lane"
    );
    view.next_channel();
    assert_eq!(
        view.wave_path(&peaks, 1.0, 40.0),
        "M 0 0.0 L 0 40.0 ",
        "One channel takes the whole height"
    );

    let (_, mut view) = stereo_view(4_000);
    assert_eq!(
        view.selection_path(&(1_000..2_000), 100.0, 40.0),
        "M 25.0 0 L 50.0 0 L 50.0 40 L 25.0 40 Z"
    );
    assert_eq!(view.playhead_path(400, 100.0, 40.0), "M 10.0 0 L 10.0 40");

    view.zoom_in();
    view.zoom_in();
    assert_eq!(view.shown(), 1_500..2_500);
    assert_eq!(
        view.selection_path(&(1_000..2_000), 100.0, 40.0),
        "M 0.0 0 L 50.0 0 L 50.0 40 L 0.0 40 Z",
        "Cut off at the edge of the view"
    );
    assert_eq!(view.selection_path(&(0..400), 100.0, 40.0), "", "Out of view");
    assert_eq!(view.playhead_path(400, 100.0, 40.0), "", "Out of view");
}
