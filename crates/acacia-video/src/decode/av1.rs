//! AV1 decoding via the system `dav1d` (feature `codec-av1`).
//!
//! Accepts an IVF elementary stream (the common AV1 container, `DKIF` magic) or
//! a raw temporal-unit stream, and decodes to RGBA frames behind the
//! [`VideoDecoder`] seam. dav1d hands back planar I420, which
//! [`crate::decode::i420_to_rgba`] converts. IVF carries a timebase, so the
//! frame rate is exact there; a raw stream falls back to [`DEFAULT_FRAME_RATE`].

use dav1d::{Decoder, Picture, PixelLayout, PlanarImageComponent};

use crate::decode::{i420_to_rgba, VideoDecoder, VideoError, VideoFrame};

/// Assumed frame rate for a raw (container-less) AV1 stream.
pub const DEFAULT_FRAME_RATE: f32 = 30.0;

/// A fully-decoded AV1 clip.
pub struct Av1Decoder {
    frames: Vec<VideoFrame>,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
}

impl Av1Decoder {
    /// Decode an AV1 stream (IVF or raw temporal units) into RGBA frames.
    pub fn new(stream: &[u8]) -> Result<Self, VideoError> {
        let (frame_rate, chunks) = split_stream(stream);
        let dt = 1.0 / f64::from(frame_rate);

        let mut decoder =
            Decoder::new().map_err(|e| VideoError::Decode(format!("dav1d init: {e}")))?;
        let mut pictures: Vec<Picture> = Vec::new();

        for chunk in chunks {
            match decoder.send_data(chunk, None, None, None) {
                Ok(()) => {}
                Err(e) if e.is_again() => loop {
                    drain(&mut decoder, &mut pictures)?;
                    match decoder.send_pending_data() {
                        Ok(()) => break,
                        Err(e) if e.is_again() => continue,
                        Err(e) => {
                            return Err(VideoError::Decode(format!("dav1d send_pending: {e}")))
                        }
                    }
                },
                Err(e) => return Err(VideoError::Decode(format!("dav1d send_data: {e}"))),
            }
            drain(&mut decoder, &mut pictures)?;
        }
        drain(&mut decoder, &mut pictures)?;

        let mut frames = Vec::with_capacity(pictures.len());
        let (mut width, mut height) = (0u32, 0u32);
        for (index, pic) in pictures.iter().enumerate() {
            let frame = picture_to_frame(pic, index as f64 * dt, dt)?;
            width = frame.width;
            height = frame.height;
            frames.push(frame);
        }

        if frames.is_empty() {
            return Err(VideoError::Empty);
        }
        let duration = frames.len() as f64 * dt;
        Ok(Self {
            frames,
            width,
            height,
            frame_rate,
            duration,
        })
    }
}

/// Drain every currently-decodable picture (returns when dav1d needs more data).
fn drain(decoder: &mut Decoder, pictures: &mut Vec<Picture>) -> Result<(), VideoError> {
    loop {
        match decoder.get_picture() {
            Ok(pic) => pictures.push(pic),
            Err(e) if e.is_again() => return Ok(()),
            Err(e) => return Err(VideoError::Decode(format!("dav1d get_picture: {e}"))),
        }
    }
}

/// Convert a decoded I420 picture to a [`VideoFrame`].
fn picture_to_frame(pic: &Picture, pts: f64, duration: f64) -> Result<VideoFrame, VideoError> {
    if pic.pixel_layout() != PixelLayout::I420 {
        return Err(VideoError::Unsupported(format!(
            "AV1 pixel layout {:?} (only I420 is supported)",
            pic.pixel_layout()
        )));
    }
    if pic.bit_depth() != 8 {
        return Err(VideoError::Unsupported(format!(
            "AV1 bit depth {} (only 8-bit is supported)",
            pic.bit_depth()
        )));
    }
    let width = pic.width() as usize;
    let height = pic.height() as usize;
    let y = pic.plane(PlanarImageComponent::Y);
    let u = pic.plane(PlanarImageComponent::U);
    let v = pic.plane(PlanarImageComponent::V);
    let y_stride = pic.stride(PlanarImageComponent::Y) as usize;
    let uv_stride = pic.stride(PlanarImageComponent::U) as usize;
    let rgba = i420_to_rgba(
        y.as_ref(),
        u.as_ref(),
        v.as_ref(),
        y_stride,
        uv_stride,
        width,
        height,
    );
    Ok(VideoFrame {
        rgba,
        width: width as u32,
        height: height as u32,
        pts,
        duration,
    })
}

/// Split an AV1 stream into per-frame chunks, returning the frame rate. IVF is
/// parsed for exact timing + framing; anything else is treated as one raw
/// temporal-unit blob at [`DEFAULT_FRAME_RATE`].
fn split_stream(stream: &[u8]) -> (f32, Vec<Vec<u8>>) {
    if let Some(parsed) = parse_ivf(stream) {
        return parsed;
    }
    (DEFAULT_FRAME_RATE, vec![stream.to_vec()])
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(off..off + 2)?.try_into().ok()?))
}
fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}

/// Parse an IVF container into (frame_rate, per-frame data). Returns `None` if
/// the bytes are not IVF.
fn parse_ivf(buf: &[u8]) -> Option<(f32, Vec<Vec<u8>>)> {
    if buf.len() < 32 || &buf[0..4] != b"DKIF" {
        return None;
    }
    let header_len = read_u16(buf, 6)? as usize;
    let timebase_den = read_u32(buf, 16)?;
    let timebase_num = read_u32(buf, 20)?;
    let frame_rate = if timebase_num == 0 {
        DEFAULT_FRAME_RATE
    } else {
        (timebase_den as f32 / timebase_num as f32).clamp(1.0, 240.0)
    };

    let mut chunks = Vec::new();
    let mut pos = header_len.max(32);
    while pos + 12 <= buf.len() {
        let size = read_u32(buf, pos)? as usize;
        pos += 12; // 4-byte size + 8-byte timestamp
        let data = buf.get(pos..pos + size)?;
        chunks.push(data.to_vec());
        pos += size;
    }
    Some((frame_rate, chunks))
}

impl VideoDecoder for Av1Decoder {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn frame_rate(&self) -> f32 {
        self.frame_rate
    }
    fn duration(&self) -> f64 {
        self.duration
    }
    fn frame_count(&self) -> usize {
        self.frames.len()
    }
    fn frame(&self, index: usize) -> Option<&VideoFrame> {
        self.frames.get(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rav1e::prelude::*;

    /// Encode `n` solid-luma frames with rav1e and wrap them as an IVF stream.
    fn encode_av1_ivf(n: usize, w: usize, h: usize) -> Vec<u8> {
        let enc_cfg = EncoderConfig {
            width: w,
            height: h,
            speed_settings: SpeedSettings::from_preset(10),
            ..Default::default()
        };
        let cfg = Config::new().with_encoder_config(enc_cfg).with_threads(1);
        let mut ctx: Context<u8> = cfg.new_context().expect("rav1e context");

        let (cw, ch) = (w / 2, h / 2);
        for f in 0..n {
            let y = vec![40 + f as u8 * 30; w * h];
            let u = vec![100u8; cw * ch];
            let v = vec![150u8; cw * ch];
            let mut frame = ctx.new_frame();
            frame.planes[0].copy_from_raw_u8(&y, w, 1);
            frame.planes[1].copy_from_raw_u8(&u, cw, 1);
            frame.planes[2].copy_from_raw_u8(&v, cw, 1);
            ctx.send_frame(frame).expect("send_frame");
        }
        ctx.flush();

        let mut packets: Vec<Vec<u8>> = Vec::new();
        loop {
            match ctx.receive_packet() {
                Ok(pkt) => packets.push(pkt.data),
                Err(EncoderStatus::Encoded) => continue,
                Err(EncoderStatus::LimitReached) | Err(EncoderStatus::NeedMoreData) => break,
                Err(e) => panic!("rav1e: {e:?}"),
            }
        }

        // Wrap as IVF.
        let mut ivf = Vec::new();
        ivf.extend_from_slice(b"DKIF");
        ivf.extend_from_slice(&0u16.to_le_bytes()); // version
        ivf.extend_from_slice(&32u16.to_le_bytes()); // header length
        ivf.extend_from_slice(b"AV01");
        ivf.extend_from_slice(&(w as u16).to_le_bytes());
        ivf.extend_from_slice(&(h as u16).to_le_bytes());
        ivf.extend_from_slice(&30u32.to_le_bytes()); // timebase den
        ivf.extend_from_slice(&1u32.to_le_bytes()); // timebase num
        ivf.extend_from_slice(&(packets.len() as u32).to_le_bytes());
        ivf.extend_from_slice(&0u32.to_le_bytes()); // reserved
        for (i, data) in packets.iter().enumerate() {
            ivf.extend_from_slice(&(data.len() as u32).to_le_bytes());
            ivf.extend_from_slice(&(i as u64).to_le_bytes());
            ivf.extend_from_slice(data);
        }
        ivf
    }

    #[test]
    fn decodes_ivf_stream() {
        let ivf = encode_av1_ivf(3, 64, 64);
        let decoder = Av1Decoder::new(&ivf).expect("decode av1");
        assert_eq!(decoder.frame_count(), 3, "all three frames decode");
        assert_eq!(decoder.dimensions(), (64, 64));
        assert!(
            (decoder.frame_rate() - 30.0).abs() < 1e-3,
            "IVF timebase -> 30fps"
        );

        let frame = decoder.frame(0).unwrap();
        assert_eq!(frame.rgba.len(), 64 * 64 * 4);
        assert_eq!(frame.rgba[3], 255, "opaque alpha");
        // Y=40 (limited range) decodes to a dark, near-neutral pixel.
        assert!(frame.rgba[0] < 80 && frame.rgba[1] < 80 && frame.rgba[2] < 80);
    }

    #[test]
    fn rejects_garbage() {
        assert!(Av1Decoder::new(b"not an av1 stream").is_err());
    }
}
