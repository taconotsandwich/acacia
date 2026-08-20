use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioCodec {
    Wav,
    Vorbis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioClipLoadType {
    Buffer,
    Streaming,
}

#[derive(Debug, Clone)]
pub enum AudioClipData {
    Buffer(Arc<[f32]>),
    Streaming {
        path: PathBuf,
        codec: AudioCodec,
        encoded: Option<Arc<[u8]>>,
    },
}

impl AudioClipData {
    pub fn load_type(&self) -> AudioClipLoadType {
        match self {
            AudioClipData::Buffer(_) => AudioClipLoadType::Buffer,
            AudioClipData::Streaming { .. } => AudioClipLoadType::Streaming,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioClip {
    pub load_type: AudioClipLoadType,
    pub data: AudioClipData,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration: f64,
}

impl AudioClip {
    pub fn buffered(
        data: Arc<[f32]>,
        sample_rate: u32,
        channels: u16,
        frames: u64,
        duration: f64,
    ) -> Self {
        Self {
            load_type: AudioClipLoadType::Buffer,
            data: AudioClipData::Buffer(data),
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    pub fn streaming(
        path: PathBuf,
        codec: AudioCodec,
        sample_rate: u32,
        channels: u16,
        frames: u64,
        duration: f64,
    ) -> Self {
        Self {
            load_type: AudioClipLoadType::Streaming,
            data: AudioClipData::Streaming {
                path,
                codec,
                encoded: None,
            },
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    pub fn streaming_encoded(
        path: PathBuf,
        codec: AudioCodec,
        encoded: Arc<[u8]>,
        sample_rate: u32,
        channels: u16,
        frames: u64,
        duration: f64,
    ) -> Self {
        Self {
            load_type: AudioClipLoadType::Streaming,
            data: AudioClipData::Streaming {
                path,
                codec,
                encoded: Some(encoded),
            },
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    pub fn load_type_matches_data(&self) -> bool {
        self.load_type == self.data.load_type()
    }
}

impl Resource for AudioClip {}
impl Asset for AudioClip {
    const TYPE_NAME: &'static str = "acacia.audio.audioclip";
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn audio_clip_is_asset() {
        let clip = AudioClip {
            load_type: AudioClipLoadType::Buffer,
            data: AudioClipData::Buffer(Arc::from(vec![0.0f32; 44100].as_slice())),
            sample_rate: 44100,
            channels: 1,
            frames: 44100,
            duration: 1.0,
        };
        // If this compiles, AudioClip implements Asset.
        fn assert_asset<T: Asset>(_: T) {}
        assert_asset(clip);
    }

    #[test]
    fn buffered_clip_metadata_matches_data() {
        let clip = AudioClip::buffered(
            Arc::from([0.0f32, 0.0].as_slice()),
            48_000,
            1,
            2,
            2.0 / 48_000.0,
        );

        assert_eq!(clip.load_type, AudioClipLoadType::Buffer);
        assert!(clip.load_type_matches_data());
    }

    #[test]
    fn streaming_wav_clip_metadata_matches_data() {
        let clip = AudioClip::streaming(
            PathBuf::from("music.wav"),
            AudioCodec::Wav,
            48_000,
            2,
            96_000,
            2.0,
        );

        assert_eq!(clip.load_type, AudioClipLoadType::Streaming);
        assert!(clip.load_type_matches_data());
        match clip.data {
            AudioClipData::Streaming { codec, encoded, .. } => {
                assert_eq!(codec, AudioCodec::Wav);
                assert!(encoded.is_none());
            }
            AudioClipData::Buffer(_) => panic!("expected streaming clip data"),
        }
    }

    #[test]
    fn streaming_vorbis_clip_metadata_matches_data() {
        let clip = AudioClip::streaming(
            PathBuf::from("music.ogg"),
            AudioCodec::Vorbis,
            48_000,
            2,
            96_000,
            2.0,
        );

        assert_eq!(clip.load_type, AudioClipLoadType::Streaming);
        assert!(clip.load_type_matches_data());
        match clip.data {
            AudioClipData::Streaming { codec, encoded, .. } => {
                assert_eq!(codec, AudioCodec::Vorbis);
                assert!(encoded.is_none());
            }
            AudioClipData::Buffer(_) => panic!("expected streaming clip data"),
        }
    }

    #[test]
    fn streaming_encoded_clip_keeps_compressed_bytes() {
        let clip = AudioClip::streaming_encoded(
            PathBuf::from("music.wav"),
            AudioCodec::Wav,
            Arc::from([1u8, 2, 3].as_slice()),
            48_000,
            2,
            96_000,
            2.0,
        );

        assert!(clip.load_type_matches_data());
        match clip.data {
            AudioClipData::Streaming { encoded, .. } => {
                assert_eq!(encoded.unwrap().as_ref(), &[1, 2, 3]);
            }
            AudioClipData::Buffer(_) => panic!("expected streaming clip data"),
        }
    }
}
