//! Planar YUV to packed RGBA8 on the CPU.
//!
//! Two callers, for two different reasons. The editor's poster and thumbnail
//! paths want pixels on the CPU and permanently will. The playback path uses
//! this only until the planar upload and its shader land, after which it hands
//! the planes to the GPU untouched and this conversion happens per fragment.
//!
//! The transfer function is deliberately left alone: these coefficients undo
//! the YUV matrix and nothing else, so the RGB that comes out is encoded with
//! whatever curve the source used. Reinterpreting it is the colour contract's
//! job, not this function's.

use thiserror::Error;

use super::{ColorMatrix, ColorRange, Yuv420Planes};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlaneError {
    #[error("video frame dimensions {width}x{height} are out of range")]
    Dimensions { width: u32, height: u32 },
    #[error("{plane} plane stride {stride} is shorter than its {needed}-byte row")]
    Stride {
        plane: &'static str,
        stride: usize,
        needed: usize,
    },
    #[error("{plane} plane holds {len} bytes, short of the {needed} its stride and height need")]
    Truncated {
        plane: &'static str,
        len: usize,
        needed: usize,
    },
    #[error("video frame needs more memory than is available")]
    Allocation,
}

/// `R = y_scale * (Y - y_offset) + r_v * (V - 128)`, and likewise for G and B
/// with chroma centred on 128. The four sets below are the BT.601 and BT.709
/// matrices in their limited- and full-range forms.
struct Coefficients {
    y_scale: f32,
    y_offset: f32,
    r_v: f32,
    g_u: f32,
    g_v: f32,
    b_u: f32,
}

const BT601_LIMITED: Coefficients = Coefficients {
    y_scale: 1.164_383,
    y_offset: 16.0,
    r_v: 1.596_027,
    g_u: -0.391_762,
    g_v: -0.812_968,
    b_u: 2.017_232,
};

const BT601_FULL: Coefficients = Coefficients {
    y_scale: 1.0,
    y_offset: 0.0,
    r_v: 1.402,
    g_u: -0.344_136,
    g_v: -0.714_136,
    b_u: 1.772,
};

const BT709_LIMITED: Coefficients = Coefficients {
    y_scale: 1.164_383,
    y_offset: 16.0,
    r_v: 1.792_741,
    g_u: -0.213_249,
    g_v: -0.532_909,
    b_u: 2.112_402,
};

const BT709_FULL: Coefficients = Coefficients {
    y_scale: 1.0,
    y_offset: 0.0,
    r_v: 1.574_8,
    g_u: -0.187_324,
    g_v: -0.468_124,
    b_u: 1.855_6,
};

const fn coefficients(matrix: ColorMatrix, range: ColorRange) -> &'static Coefficients {
    match (matrix, range) {
        (ColorMatrix::Bt601, ColorRange::Limited) => &BT601_LIMITED,
        (ColorMatrix::Bt601, ColorRange::Full) => &BT601_FULL,
        (ColorMatrix::Bt709, ColorRange::Limited) => &BT709_LIMITED,
        (ColorMatrix::Bt709, ColorRange::Full) => &BT709_FULL,
    }
}

pub(super) fn yuv420_to_rgba8(
    planes: &Yuv420Planes,
    width: u32,
    height: u32,
    matrix: ColorMatrix,
    range: ColorRange,
) -> Result<Vec<u8>, PlaneError> {
    let out_of_range = PlaneError::Dimensions { width, height };
    let (columns, rows) = (width as usize, height as usize);
    if columns == 0 || rows == 0 {
        return Err(out_of_range);
    }
    let chroma_columns = columns.div_ceil(2);
    let chroma_rows = rows.div_ceil(2);

    check_plane("luma", &planes.y, planes.y_stride, columns, rows)?;
    check_plane(
        "Cb",
        &planes.u,
        planes.uv_stride,
        chroma_columns,
        chroma_rows,
    )?;
    check_plane(
        "Cr",
        &planes.v,
        planes.uv_stride,
        chroma_columns,
        chroma_rows,
    )?;

    let len = columns
        .checked_mul(rows)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(out_of_range)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(len)
        .map_err(|_| PlaneError::Allocation)?;

    let coefficients = coefficients(matrix, range);
    for row in 0..rows {
        let luma_row = &planes.y[row * planes.y_stride..][..columns];
        let chroma_offset = (row >> 1) * planes.uv_stride;
        let cb_row = &planes.u[chroma_offset..][..chroma_columns];
        let cr_row = &planes.v[chroma_offset..][..chroma_columns];
        for (column, &luma) in luma_row.iter().enumerate() {
            let luma = (f32::from(luma) - coefficients.y_offset) * coefficients.y_scale;
            let cb = f32::from(cb_row[column >> 1]) - 128.0;
            let cr = f32::from(cr_row[column >> 1]) - 128.0;
            rgba.push(to_u8(luma + coefficients.r_v * cr));
            rgba.push(to_u8(luma + coefficients.g_u * cb + coefficients.g_v * cr));
            rgba.push(to_u8(luma + coefficients.b_u * cb));
            rgba.push(u8::MAX);
        }
    }
    Ok(rgba)
}

/// The row slicing above indexes `row * stride .. + row_bytes` for every row,
/// so the last row needs `row_bytes` past its own offset and no more.
fn check_plane(
    plane: &'static str,
    data: &[u8],
    stride: usize,
    row_bytes: usize,
    rows: usize,
) -> Result<(), PlaneError> {
    if stride < row_bytes {
        return Err(PlaneError::Stride {
            plane,
            stride,
            needed: row_bytes,
        });
    }
    let needed = rows
        .saturating_sub(1)
        .saturating_mul(stride)
        .saturating_add(row_bytes);
    if data.len() < needed {
        return Err(PlaneError::Truncated {
            plane,
            len: data.len(),
            needed,
        });
    }
    Ok(())
}

fn to_u8(value: f32) -> u8 {
    value.clamp(0.0, 255.0).round() as u8
}

#[cfg(test)]
#[path = "../tests/decode/convert/mod.rs"]
mod tests;
