use std::sync::Barrier;
use std::thread;

use ffmpeg_next as ff;

use crate::SerializedVideoEncoder;

const THREADS: usize = 16;
const LIFECYCLES_PER_THREAD: usize = 24;

/// SVT-AV1's process-global processor table must not be initialized or freed
/// by two encoder lifecycles at once.
#[test]
fn concurrent_svt_av1_encoder_lifecycles_are_serialized() {
    crate::decoder::init_ffmpeg().expect("initialize FFmpeg for the encoder lifecycle test");
    let Some(codec) = ff::encoder::find_by_name("libsvtav1") else {
        return;
    };
    let barrier = Barrier::new(THREADS);

    thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                barrier.wait();
                for _ in 0..LIFECYCLES_PER_THREAD {
                    let mut context = ff::codec::context::Context::new_with_codec(codec)
                        .encoder()
                        .video()
                        .expect("create the SVT-AV1 encoder context");
                    context.set_width(64);
                    context.set_height(64);
                    context.set_format(ff::format::Pixel::YUV420P);
                    context.set_time_base(ff::Rational::new(1, 30));
                    context.set_frame_rate(Some(ff::Rational::new(30, 1)));
                    context.set_gop(120);

                    let encoder = SerializedVideoEncoder::open(context, codec, None)
                        .expect("open the SVT-AV1 encoder");
                    drop(encoder);
                }
            });
        }
    });
}
