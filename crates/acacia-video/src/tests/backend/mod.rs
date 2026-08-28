//! The decode seam, exercised by a backend that is not FFmpeg.
//!
//! A trait only abstracts over something if a second implementation can be
//! written against it. This one is deliberately trivial and depends on nothing:
//! it is what the rav1d and hardware backends have to look like from outside.

use super::*;
use crate::decode::{FramePayload, Yuv420Planes};
use crate::format::{VideoCodec, VideoContainer};
use std::sync::atomic::{AtomicBool, Ordering};

/// A decoder over a synthetic clip: `count` frames, each a flat grey plane.
struct CountingDecoder {
    count: usize,
    next: usize,
    interrupted: Arc<Interrupted>,
}

#[derive(Default)]
struct Interrupted(AtomicBool);

impl DecodeInterrupt for Interrupted {
    fn interrupt(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl CountingDecoder {
    fn new(count: usize) -> Self {
        Self {
            count,
            next: 0,
            interrupted: Arc::new(Interrupted::default()),
        }
    }
}

const FRAME_RATE: f32 = 10.0;

impl VideoDecoder for CountingDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        if self.interrupted.0.load(Ordering::SeqCst) {
            return Err(VideoError::Decode("interrupted".into()));
        }
        if self.next >= self.count {
            return Ok(None);
        }
        let index = self.next;
        self.next += 1;
        Ok(Some(VideoFrame {
            payload: FramePayload::Yuv420Planar(Yuv420Planes {
                y: vec![index as u8; 4],
                u: vec![128; 1],
                v: vec![128; 1],
                y_stride: 2,
                uv_stride: 1,
            }),
            width: 2,
            height: 2,
            color: Default::default(),
            geometry: Default::default(),
            pts: index as f64 / f64::from(FRAME_RATE),
            duration: 1.0 / f64::from(FRAME_RATE),
        }))
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        if !time.is_finite() {
            return Err(VideoError::Decode("seek time must be finite".into()));
        }
        self.next = ((time * f64::from(FRAME_RATE)).floor().max(0.0) as usize).min(self.count);
        Ok(())
    }

    fn dimensions(&self) -> (u32, u32) {
        (2, 2)
    }

    fn frame_rate(&self) -> f32 {
        FRAME_RATE
    }

    fn duration(&self) -> f64 {
        self.count as f64 / f64::from(FRAME_RATE)
    }

    fn frame_count(&self) -> Option<usize> {
        Some(self.count)
    }

    fn audio(&self) -> Option<VideoAudioTrack> {
        None
    }

    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        None
    }

    // A backend naming something the engine does not model is the case
    // `Other` exists for, so the synthetic decoder uses it rather than
    // borrowing a real codec's name.
    fn codec(&self) -> VideoCodec {
        VideoCodec::Other("counting".into())
    }

    fn container(&self) -> VideoContainer {
        VideoContainer::Other("none".into())
    }

    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt>> {
        Some(self.interrupted.clone())
    }
}

fn boxed(count: usize) -> Box<dyn VideoDecoder> {
    Box::new(CountingDecoder::new(count))
}

/// Three planes of one type, copied in one call: distinct contents per plane
/// are what would catch them being swapped.
#[test]
fn copying_planes_keeps_each_one_distinct() {
    let planes = Yuv420Planes::copy_from(&[1, 2, 3, 4], &[5, 6], &[7, 8], 2, 1).expect("copy");
    assert_eq!(planes.y, [1, 2, 3, 4]);
    assert_eq!(planes.u, [5, 6]);
    assert_eq!(planes.v, [7, 8]);
    assert_eq!(planes.y_stride, 2);
    assert_eq!(planes.uv_stride, 1);
}

#[test]
fn any_decoder_answering_the_trait_satisfies_the_decode_contract() {
    let mut decoder = boxed(3);
    assert_eq!(decoder.dimensions(), (2, 2));
    assert_eq!(decoder.frame_count(), Some(3));
    assert!((decoder.duration() - 0.3).abs() < 1e-9);

    let mut seen = Vec::new();
    while let Some(frame) = decoder.next_frame().expect("decode") {
        seen.push(frame.pts);
    }
    assert_eq!(
        seen.len(),
        3,
        "frames arrive in presentation order then stop"
    );
    assert!(seen.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        decoder.next_frame().expect("decode").is_none(),
        "end of stream is stable, not a one-shot"
    );
}

#[test]
fn seeking_repositions_the_next_frame() {
    let mut decoder = boxed(10);
    decoder.seek(0.5).expect("seek");
    let frame = decoder.next_frame().expect("decode").expect("a frame");
    assert!((frame.pts - 0.5).abs() < 1e-9);
    assert!(
        decoder.seek(f64::NAN).is_err(),
        "a non-finite seek is refused"
    );
}

#[test]
fn an_interrupt_handle_aborts_a_decoder_from_another_thread() {
    // The point of the handle: teardown holds it while a worker owns the
    // decoder, so it has to be usable without touching the decoder itself.
    let decoder = CountingDecoder::new(1_000_000);
    let handle = decoder
        .interrupt_handle()
        .expect("this backend can interrupt");
    let mut decoder: Box<dyn VideoDecoder> = Box::new(decoder);

    let worker = std::thread::spawn(move || loop {
        match decoder.next_frame() {
            Ok(Some(_)) => continue,
            Ok(None) => return Ok(()),
            Err(error) => return Err(error),
        }
    });
    handle.interrupt();
    let outcome = worker.join().expect("worker did not panic");
    assert!(
        outcome.is_err(),
        "the decode loop stopped because it was told to"
    );
}

#[test]
fn a_decoder_without_an_interrupt_says_so_rather_than_pretending() {
    // FFmpeg is that decoder today, and a caller bounding its teardown has to
    // be able to tell the difference.
    struct Uninterruptible;
    impl VideoDecoder for Uninterruptible {
        fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
            Ok(None)
        }
        fn seek(&mut self, _time: f64) -> Result<(), VideoError> {
            Ok(())
        }
        fn dimensions(&self) -> (u32, u32) {
            (0, 0)
        }
        fn frame_rate(&self) -> f32 {
            1.0
        }
        fn duration(&self) -> f64 {
            0.0
        }
        fn frame_count(&self) -> Option<usize> {
            None
        }
        fn audio(&self) -> Option<VideoAudioTrack> {
            None
        }
        fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
            None
        }
        fn codec(&self) -> VideoCodec {
            VideoCodec::Other("none".into())
        }
        fn container(&self) -> VideoContainer {
            VideoContainer::Other("none".into())
        }
    }
    assert!(Uninterruptible.interrupt_handle().is_none());
}
