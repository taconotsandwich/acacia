//! The YUV matrices, and the CPU conversion that still uses them directly.
//!
//! One set of coefficients, two consumers. The editor's poster and thumbnail
//! paths want pixels on the CPU and permanently will, so they convert here.
//! Playback hands its planes to the GPU untouched and converts per fragment,
//! so it takes the same coefficients as a matrix and does the arithmetic in a
//! shader. Both read [`coefficients`], which is the point: the two paths
//! cannot drift apart into two different pictures of the same frame.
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

/// The same coefficients as a column-major `mat4x4<f32>`, taking normalized
/// `(Y, Cb, Cr, 1)` to non-linear R'G'B'.
///
/// The CPU path above works in 0-255 units because that is what the planes
/// hold; a shader samples `R8Unorm` and gets 0-1, so the scaling and the
/// chroma recentring fold into the matrix instead of being separate steps.
/// Per component that is
/// `R = y_scale * y + r_v * cr - (y_scale * y_offset + r_v * 128) / 255`,
/// which is the constant term in the fourth column.
///
/// Column-major, because that is how WGSL reads a `mat4x4<f32>` out of a
/// uniform and how `wgpu::ExternalTextureDescriptor` publishes the same
/// matrix -- adopting that type later should not have to transpose anything.
pub(super) fn yuv_conversion_matrix(matrix: ColorMatrix, range: ColorRange) -> [f32; 16] {
    let c = coefficients(matrix, range);
    let bias = |chroma: f32| -(c.y_scale * c.y_offset + chroma * 128.0) / 255.0;
    [
        c.y_scale,
        c.y_scale,
        c.y_scale,
        0.0,
        0.0,
        c.g_u,
        c.b_u,
        0.0,
        c.r_v,
        c.g_v,
        0.0,
        0.0,
        bias(c.r_v),
        bias(c.g_u + c.g_v),
        bias(c.b_u),
        1.0,
    ]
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
