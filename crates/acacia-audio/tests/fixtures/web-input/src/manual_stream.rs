use acacia_audio::engine::AudioClipInternal;
use super::*;
use acacia_audio::{AudioClip, AudioCodec, AudioMixerSettings, AudioPlayOptions, Audio, engine::AudioState};

#[wasm_bindgen]
pub fn check_manual_encoded_stream() -> Result<(), JsValue> {
    let frames = 8192;
    let rate = 44_100_u32;
    let samples: Vec<i16> = (0..frames).map(|frame| ((frame % 31) * 257) as i16).collect();
    let pcm: Arc<[f32]> = samples.iter().map(|sample| f32::from(*sample) / 32768.0).collect();
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + frames * 2_u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&(frames * 2).to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    let duration = f64::from(frames) / f64::from(rate);
    let clips = [
        AudioClip::buffered(pcm, rate, 1, u64::from(frames), duration),
        acacia_audio::engine::streaming_encoded_clip(
            "manual.wav".into(),
            AudioCodec::Wav,
            wav.into(),
            rate,
            1,
            u64::from(frames),
            duration,
        ),
    ];
    let mut expected: Option<Vec<f32>> = None;
    for clip in clips {
        let mut app = App::new();
        app.add_resource(AudioMixerSettings {
            sample_rate: 48_000,
            buffer_size: 256,
            stream_ring_ms: 1,
            stream_decode_frames: 128,
            ..Default::default()
        });
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions {
                    playback_rate: 1.3,
                    ..Default::default()
                },
            )
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
        let output = state
            .render(12_000)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        if state.diagnostics().stream_underrun_frames != 0 {
            return Err(JsValue::from_str("manual encoded decoder starved"));
        }
        if let Some(expected) = &expected {
            if let Some(index) = expected.iter().zip(&output).position(|(a, b)| (*a - *b).abs() > 1e-6) {
                return Err(JsValue::from_str(&format!(
                    "manual encoded mismatch at {index}: {} vs {}",
                    output[index], expected[index]
                )));
            }
        } else {
            if !output.iter().any(|sample| sample.abs() > 0.01) {
                return Err(JsValue::from_str("buffered reference is silent"));
            }
            expected = Some(output);
        }
    }
    Ok(())
}
