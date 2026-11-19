//! One encoder per codec. Each takes interleaved PCM already at the profile's
//! channels and rate and returns a whole file the runtime's decoder reads.

use std::io::Cursor;

use acacia_audio::AudioCodec;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use rusty_mp3::{Mp3Encoder, Mp3EncoderConfig, vbr_quality_index};

/// Fixed so the same input always encodes to the same bytes.
const OGG_SERIAL: u32 = 1;
const OGG_PACKETS_PER_PAGE: usize = 32;

const OPUS_RATE: u64 = 48_000;
const OPUS_FRAMES_PER_SECOND: u32 = 50;
/// The output buffer libopus recommends, comfortably above any one packet.
const OPUS_MAX_PACKET: usize = 4_000;
const OPUS_COMPLEXITY: u8 = 10;
const OPUS_MIN_BITS_PER_CHANNEL: f32 = 16_000.0;
const OPUS_MAX_BITS_PER_CHANNEL: f32 = 128_000.0;

/// `channels` and `sample_rate` have passed `AudioConversionSettings::validate`
/// for `codec`.
pub(super) fn encode(
    codec: AudioCodec,
    quality: f32,
    pcm: &[f32],
    channels: u16,
    sample_rate: u32,
) -> Result<Vec<u8>, String> {
    match codec {
        AudioCodec::Wav => encode_wav(pcm, channels, sample_rate),
        AudioCodec::Flac => encode_flac(pcm, channels, sample_rate),
        AudioCodec::Qoa => {
            let frames = pcm.len() / usize::from(channels);
            u32::try_from(frames).map_err(|_| "QOA holds fewer than 2^32 frames".to_string())?;
            Ok(super::qoa::encode_qoa(
                pcm,
                usize::from(channels),
                sample_rate,
            ))
        }
        AudioCodec::Vorbis => Err("Vorbis has no encoder".to_string()),
        AudioCodec::Mp3 => encode_mp3(pcm, channels, sample_rate, quality),
        AudioCodec::Opus => encode_opus(pcm, channels, sample_rate, quality),
    }
}

/// 32-bit float, which keeps whatever the source's decoder produced.
fn encode_wav(pcm: &[f32], channels: u16, sample_rate: u32) -> Result<Vec<u8>, String> {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let wav_error = |error: hound::Error| format!("WAV: {error}");
    let mut out = Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(&mut out, spec).map_err(wav_error)?;
    for sample in pcm {
        writer.write_sample(*sample).map_err(wav_error)?;
    }
    writer.finalize().map_err(wav_error)?;
    Ok(out.into_inner())
}

/// 24-bit, so a 16-bit source stays exact.
fn encode_flac(pcm: &[f32], channels: u16, sample_rate: u32) -> Result<Vec<u8>, String> {
    const BITS: usize = 24;
    const FULL_SCALE: f32 = 8_388_608.0;
    let samples: Vec<i32> = pcm
        .iter()
        .map(|sample| {
            (sample * FULL_SCALE)
                .round()
                .clamp(-FULL_SCALE, FULL_SCALE - 1.0) as i32
        })
        .collect();
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, error)| format!("FLAC config: {error:?}"))?;
    let source = flacenc::source::MemSource::from_samples(
        &samples,
        usize::from(channels),
        BITS,
        sample_rate as usize,
    );
    let mut stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|error| format!("FLAC: {error:?}"))?;
    // flacenc lowers the minimum to a short last frame. STREAMINFO's minimum
    // excludes the last block, and a reader takes unequal bounds to mean
    // variable blocking, which every one of these frame headers then contradicts.
    stream
        .stream_info_mut()
        .set_block_sizes(config.block_size, config.block_size)
        .map_err(|error| format!("FLAC: {error:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|error| format!("FLAC: {error:?}"))?;
    Ok(sink.as_slice().to_vec())
}

fn encode_mp3(
    pcm: &[f32],
    channels: u16,
    sample_rate: u32,
    quality: f32,
) -> Result<Vec<u8>, String> {
    let mp3_error = |error: rusty_mp3::Error| format!("MP3: {error}");
    let mut encoder = Mp3Encoder::new(Mp3EncoderConfig {
        bitrate_kbps: 0,
        vbr_quality: Some(vbr_quality_index((1.0 - quality) * 9.0)),
    });
    encoder
        .push_pcm_f32(pcm, channels, sample_rate)
        .map_err(mp3_error)?;
    encoder.finish();
    let mut out = Vec::new();
    loop {
        match encoder.next_packet() {
            Ok(packet) => out.extend_from_slice(&packet),
            Err(rusty_mp3::Error::Eof) => return Ok(out),
            Err(error) => return Err(mp3_error(error)),
        }
    }
}

fn encode_opus(
    pcm: &[f32],
    channels: u16,
    sample_rate: u32,
    quality: f32,
) -> Result<Vec<u8>, String> {
    let width = usize::from(channels);
    let layout = if channels == 1 {
        ropus::Channels::Mono
    } else {
        ropus::Channels::Stereo
    };
    let bits_per_channel = OPUS_MIN_BITS_PER_CHANNEL
        + quality * (OPUS_MAX_BITS_PER_CHANNEL - OPUS_MIN_BITS_PER_CHANNEL);
    let mut encoder = ropus::Encoder::builder(sample_rate, layout, ropus::Application::Audio)
        .bitrate(ropus::Bitrate::Bits(
            bits_per_channel as u32 * u32::from(channels),
        ))
        .complexity(OPUS_COMPLEXITY)
        .build()
        .map_err(|error| format!("Opus: {error}"))?;
    let frame_frames = (sample_rate / OPUS_FRAMES_PER_SECOND) as usize;
    // Granules and pre-skip count 48 kHz frames whatever the encoder's rate;
    // `Encoder::lookahead` counts frames at the encoder's rate.
    let scale = OPUS_RATE / u64::from(sample_rate);
    let lookahead = encoder.lookahead() as usize;
    let pre_skip = lookahead as u64 * scale;
    let frames = pcm.len() / width;
    let end_granule = pre_skip + frames as u64 * scale;

    let ogg_error = |error: std::io::Error| format!("Ogg: {error}");
    let mut writer = PacketWriter::new(Vec::new());
    writer
        .write_packet(
            opus_head(channels, pre_skip as u16, sample_rate),
            OGG_SERIAL,
            PacketWriteEndInfo::EndPage,
            0,
        )
        .map_err(ogg_error)?;
    writer
        .write_packet(opus_tags(), OGG_SERIAL, PacketWriteEndInfo::EndPage, 0)
        .map_err(ogg_error)?;

    let mut input = pcm.to_vec();
    let padded_frames = (frames + lookahead).div_ceil(frame_frames) * frame_frames;
    input.resize(padded_frames * width, 0.0);
    let mut packet = vec![0; OPUS_MAX_PACKET];
    let mut granule = 0;
    for (index, frame) in input.chunks_exact(frame_frames * width).enumerate() {
        let len = encoder
            .encode_float(frame, &mut packet)
            .map_err(|error| format!("Opus: {error}"))?;
        granule += frame_frames as u64 * scale;
        let last = index + 1 == padded_frames / frame_frames;
        let (end, position) = if last {
            (PacketWriteEndInfo::EndStream, end_granule)
        } else if index % OGG_PACKETS_PER_PAGE == OGG_PACKETS_PER_PAGE - 1 {
            (PacketWriteEndInfo::EndPage, granule)
        } else {
            (PacketWriteEndInfo::NormalPacket, granule)
        };
        writer
            .write_packet(packet[..len].to_vec(), OGG_SERIAL, end, position)
            .map_err(ogg_error)?;
    }
    Ok(writer.into_inner())
}

/// RFC 7845 identification header with channel mapping family 0.
fn opus_head(channels: u16, pre_skip: u16, sample_rate: u32) -> Vec<u8> {
    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1);
    head.push(channels as u8);
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&sample_rate.to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes());
    head.push(0);
    head
}

/// RFC 7845 comment header with no comments.
fn opus_tags() -> Vec<u8> {
    const VENDOR: &[u8] = b"acacia";
    let mut tags = Vec::with_capacity(16 + VENDOR.len());
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&(VENDOR.len() as u32).to_le_bytes());
    tags.extend_from_slice(VENDOR);
    tags.extend_from_slice(&0u32.to_le_bytes());
    tags
}
