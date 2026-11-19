use acacia_video::VideoError;
use ff::util::color::{Primaries, Range, Space, TransferCharacteristic};
use ffmpeg_next as ff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Color {
    space: Space,
    range: Range,
    primaries: Primaries,
    transfer: TransferCharacteristic,
}

impl Color {
    pub(super) fn from_decoder(decoder: &ff::decoder::Video) -> Result<Self, VideoError> {
        Ok(Self {
            space: matrix(
                decoder.color_space(),
                decoder.format(),
                decoder.width(),
                decoder.height(),
            )?,
            range: range(decoder.color_range(), decoder.format()),
            primaries: decoder.color_primaries(),
            transfer: decoder.color_transfer_characteristic(),
        })
    }

    pub(super) fn from_frame(frame: &ff::frame::Video) -> Result<Self, VideoError> {
        Ok(Self {
            space: matrix(
                frame.color_space(),
                frame.format(),
                frame.width(),
                frame.height(),
            )?,
            range: range(frame.color_range(), frame.format()),
            primaries: frame.color_primaries(),
            transfer: frame.color_transfer_characteristic(),
        })
    }

    pub(super) fn apply_to_encoder(self, encoder: &mut ff::codec::encoder::video::Video) {
        encoder.set_colorspace(self.space);
        encoder.set_color_range(self.range);
        encoder.set_color_primaries(self.primaries);
        encoder.set_color_transfer_characteristic(self.transfer);
    }

    pub(super) fn apply_to_frame(self, frame: &mut ff::frame::Video) {
        frame.set_color_space(self.space);
        frame.set_color_range(self.range);
        frame.set_color_primaries(self.primaries);
        frame.set_color_transfer_characteristic(self.transfer);
    }

    pub(super) fn configure_scaler(
        self,
        scaler: &mut ff::software::scaling::context::Context,
        frame: &ff::frame::Video,
    ) -> Result<(), VideoError> {
        let coefficient = if self.space == Space::BT709 {
            ff::ffi::SWS_CS_ITU709
        } else {
            ff::ffi::SWS_CS_ITU601
        };
        let destination_full = i32::from(self.range == Range::JPEG);
        let source_full = i32::from(is_rgb(frame.format()) || self.range == Range::JPEG);
        // SAFETY: the scaler is exclusively borrowed, coefficients are static
        // libswscale tables, and the function copies them before returning.
        let result = unsafe {
            let table = ff::ffi::sws_getCoefficients(coefficient);
            ff::ffi::sws_setColorspaceDetails(
                scaler.as_mut_ptr(),
                table,
                source_full,
                table,
                destination_full,
                0,
                1 << 16,
                1 << 16,
            )
        };
        if result < 0 {
            return Err(VideoError::Unsupported(format!(
                "scaler refused color profile {self:?}: {result}"
            )));
        }
        Ok(())
    }
}

fn matrix(
    space: Space,
    format: ff::format::Pixel,
    width: u32,
    height: u32,
) -> Result<Space, VideoError> {
    match space {
        Space::BT709 | Space::BT470BG | Space::SMPTE170M => Ok(space),
        Space::RGB | Space::Unspecified if is_rgb(format) => Ok(Space::BT709),
        Space::Unspecified if width < 1280 && height <= 576 => Ok(Space::SMPTE170M),
        Space::Unspecified => Ok(Space::BT709),
        explicit => Err(VideoError::Unsupported(format!(
            "transcode matrix coefficients {explicit:?} are not supported; expected BT.601 or BT.709"
        ))),
    }
}

fn range(range: Range, format: ff::format::Pixel) -> Range {
    if is_rgb(format) {
        Range::MPEG
    } else if range == Range::JPEG
        || matches!(
            format,
            ff::format::Pixel::YUVJ420P
                | ff::format::Pixel::YUVJ422P
                | ff::format::Pixel::YUVJ444P
                | ff::format::Pixel::YUVJ440P
                | ff::format::Pixel::YUVJ411P
        )
    {
        Range::JPEG
    } else {
        Range::MPEG
    }
}

fn is_rgb(format: ff::format::Pixel) -> bool {
    // SAFETY: FFmpeg returns a static descriptor or null for this enum value.
    unsafe {
        let descriptor = ff::ffi::av_pix_fmt_desc_get(format.into());
        !descriptor.is_null()
            && (*descriptor).flags
                & (ff::ffi::AV_PIX_FMT_FLAG_RGB | ff::ffi::AV_PIX_FMT_FLAG_PAL) as u64
                != 0
    }
}

#[cfg(test)]
#[path = "../../tests/transcode/color.rs"]
mod tests;
