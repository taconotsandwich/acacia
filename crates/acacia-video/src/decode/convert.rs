//! The YUV matrices, and the CPU conversion that still uses them directly.
//!
//! One set of coefficients, two consumers. The editor's poster and thumbnail
//! paths want pixels on the CPU and permanently will, so they convert here.
//! Playback hands its planes to the GPU untouched and converts per fragment,
//! so it takes the same coefficients as a matrix and does the arithmetic in a
//! shader. Both read [`coefficients`], which is the point: the two paths
//! cannot drift apart into two different pictures of the same frame.
//!
//! The YUV matrix is only the first of three steps, and the other two are
//! here too: the source's transfer function taking encoded samples to linear
//! light, and a gamut matrix taking that light into the output space. For the
//! canonical profile both are the identity, so the whole of it collapses to
//! the matrix and nothing but the matrix.

use thiserror::Error;

use super::{ColorMatrix, ColorPrimaries, ColorRange, FrameColor, TransferFunction, Yuv420Planes};

#[derive(Debug, Error)]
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
    #[error("GPU video frame readback failed: {0}")]
    Readback(#[from] acacia_gpu::GpuError),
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

/// A source primary set's 3x3 column-major matrix into
/// [`FrameColor::OUTPUT_PRIMARIES`], operating on linear light.
///
/// Derived from the published chromaticities rather than copied: each set's
/// RGB-to-XYZ matrix is built from its primaries and D65 white, and the result
/// is `XYZ_to_sRGB * RGB_to_XYZ`. Both spaces are D65, so no chromatic
/// adaptation is involved and every matrix here maps white to white exactly --
/// which is the property the test checks, because it is the one a transposed
/// or mis-scaled matrix loses.
///
/// See [`FrameColor::gamut_conversion_matrix`] for why the standard-definition
/// primaries return the identity.
pub(super) fn gamut_conversion_matrix(primaries: ColorPrimaries) -> [f32; 9] {
    match primaries {
        ColorPrimaries::Bt709 | ColorPrimaries::Bt601 => IDENTITY_GAMUT,
        ColorPrimaries::Bt2020 => BT2020_TO_SRGB,
    }
}

const IDENTITY_GAMUT: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

const BT2020_TO_SRGB: [f32; 9] = [
    1.660_491,
    -0.124_550_48,
    -0.018_150_764,
    -0.587_641_1,
    1.132_899_9,
    -0.100_578_9,
    -0.072_849_86,
    -0.008_349_422,
    1.118_729_7,
];

/// `(a, b, g, k)` for a curve, in the form
/// `wgpu::ExternalTextureTransferFunction` publishes: encoding is
/// `k * linear` below `b` and `a * linear^(1/g) - (a - 1)` at or above it, so
/// decoding is `encoded / k` below `k * b` and
/// `((encoded + (a - 1)) / a)^g` at or above it.
///
/// A pure power law has no linear segment, which this form expresses by
/// putting the breakpoint at zero: nothing is below it, `a` is one, and the
/// whole curve is the power branch. `Linear` puts the breakpoint at one
/// instead, so nothing reaches the power branch and `k` of one leaves the
/// value alone -- the same shape `ExternalTextureTransferFunction::default`
/// uses for exactly that reason.
pub(super) fn transfer_parameters(transfer: TransferFunction) -> [f32; 4] {
    match transfer {
        TransferFunction::Srgb => [1.055, 0.003_130_8, 2.4, 12.92],
        TransferFunction::Gamma22 => [1.0, 0.0, 2.2, 1.0],
        TransferFunction::Gamma28 => [1.0, 0.0, 2.8, 1.0],
        TransferFunction::Linear => [1.0, 1.0, 1.0, 1.0],
    }
}

/// Undo `transfer`, reaching linear light.
fn to_linear(value: f32, [a, b, g, k]: [f32; 4]) -> f32 {
    if value < k * b {
        value / k
    } else {
        ((value + (a - 1.0)) / a).max(0.0).powf(g)
    }
}

/// Apply [`FrameColor::OUTPUT_TRANSFER`], leaving the output space.
fn from_output_linear(value: f32) -> f32 {
    let [a, b, g, k] = transfer_parameters(FrameColor::OUTPUT_TRANSFER);
    if value < b {
        value * k
    } else {
        a * value.max(0.0).powf(1.0 / g) - (a - 1.0)
    }
}

/// Move one encoded pixel from the source's colour space into the output's.
///
/// Out-of-gamut light is clipped rather than mapped. A BT.2020 source can
/// name colours sRGB has no way to show, and inventing a rendering intent for
/// them is a decision this lane does not have the evidence to make -- clipping
/// is at least the same decision the display would make.
///
/// The input is clamped first for a different reason. Limited-range luma below
/// 16 or above 235 leaves the matrix outside 0..1, and that is not a colour in
/// the source's space at all -- there is no light it names for a curve to undo.
/// The shader clamps in the same place and for the same reason, and the two
/// have to agree pixel for pixel.
fn to_output_space(rgb: [f32; 3], color: FrameColor) -> [f32; 3] {
    let source = color.src_transfer_function();
    let gamut = gamut_conversion_matrix(color.primaries);
    let linear = rgb.map(|channel| to_linear(channel.clamp(0.0, 1.0), source));
    std::array::from_fn(|row| {
        let mixed = gamut[row] * linear[0] + gamut[row + 3] * linear[1] + gamut[row + 6] * linear[2];
        from_output_linear(mixed.clamp(0.0, 1.0))
    })
}

pub(super) fn yuv420_to_rgba8(
    planes: &Yuv420Planes,
    width: u32,
    height: u32,
    color: FrameColor,
) -> Result<Vec<u8>, PlaneError> {
    let out_of_range = PlaneError::Dimensions { width, height };
    let (columns, rows) = (width as usize, height as usize);
    if columns == 0 || rows == 0 {
        return Err(out_of_range);
    }
    let chroma_columns = columns.div_ceil(2);
    let chroma_rows = rows.div_ceil(2);

    check_plane("luma", &planes.y, planes.y_stride, columns, rows)?;
    check_plane("Cb", &planes.u, planes.uv_stride, chroma_columns, chroma_rows)?;
    check_plane("Cr", &planes.v, planes.uv_stride, chroma_columns, chroma_rows)?;

    let len = columns
        .checked_mul(rows)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(out_of_range)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(len).map_err(|_| PlaneError::Allocation)?;

    // A source already in the output space skips the round trip through linear
    // light entirely, rather than multiplying by an identity and undoing a
    // curve it is about to reapply. That is every clip the canonical import
    // path produces and every clip that signals nothing, so the branch is the
    // common case rather than a shortcut for one.
    let convert = !color.is_output_space();
    let coefficients = coefficients(color.matrix, color.range);
    for row in 0..rows {
        let luma_row = &planes.y[row * planes.y_stride..][..columns];
        let chroma_offset = (row >> 1) * planes.uv_stride;
        let cb_row = &planes.u[chroma_offset..][..chroma_columns];
        let cr_row = &planes.v[chroma_offset..][..chroma_columns];
        for (column, &luma) in luma_row.iter().enumerate() {
            let luma = (f32::from(luma) - coefficients.y_offset) * coefficients.y_scale;
            let cb = f32::from(cb_row[column >> 1]) - 128.0;
            let cr = f32::from(cr_row[column >> 1]) - 128.0;
            let mut rgb = [
                luma + coefficients.r_v * cr,
                luma + coefficients.g_u * cb + coefficients.g_v * cr,
                luma + coefficients.b_u * cb,
            ];
            if convert {
                rgb = to_output_space(rgb.map(|channel| channel / 255.0), color).map(|channel| channel * 255.0);
            }
            rgba.extend(rgb.map(to_u8));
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
    let needed = rows.saturating_sub(1).saturating_mul(stride).saturating_add(row_bytes);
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

pub(super) fn yuv420_from_nv12_bytes(
    y: Vec<u8>,
    uv: &[u8],
    width: u32,
    height: u32,
    y_stride: usize,
    uv_stride_samples: usize,
) -> Result<Yuv420Planes, PlaneError> {
    let columns = width as usize;
    let rows = height as usize;
    if columns == 0 || rows == 0 {
        return Err(PlaneError::Dimensions { width, height });
    }
    check_plane("luma", &y, y_stride, columns, rows)?;
    let chroma_columns = columns.div_ceil(2);
    let chroma_rows = rows.div_ceil(2);
    if uv_stride_samples < chroma_columns {
        return Err(PlaneError::Stride {
            plane: "chroma",
            stride: uv_stride_samples * 2,
            needed: chroma_columns * 2,
        });
    }
    let uv_row_stride = uv_stride_samples
        .checked_mul(2)
        .ok_or(PlaneError::Dimensions { width, height })?;
    check_plane("chroma", uv, uv_row_stride, chroma_columns * 2, chroma_rows)?;

    let tight_y = if y_stride == columns && y.len() == columns * rows {
        y
    } else {
        let mut tight = Vec::new();
        tight
            .try_reserve_exact(columns * rows)
            .map_err(|_| PlaneError::Allocation)?;
        for row in 0..rows {
            tight.extend_from_slice(&y[row * y_stride..][..columns]);
        }
        tight
    };
    let sample_count = chroma_columns
        .checked_mul(chroma_rows)
        .ok_or(PlaneError::Dimensions { width, height })?;
    let mut u = Vec::new();
    let mut v = Vec::new();
    u.try_reserve_exact(sample_count).map_err(|_| PlaneError::Allocation)?;
    v.try_reserve_exact(sample_count).map_err(|_| PlaneError::Allocation)?;
    for row in 0..chroma_rows {
        let start = row * uv_row_stride;
        for pair in uv[start..][..chroma_columns * 2].as_chunks::<2>().0 {
            u.push(pair[0]);
            v.push(pair[1]);
        }
    }
    Ok(Yuv420Planes {
        y: tight_y,
        u,
        v,
        y_stride: columns,
        uv_stride: chroma_columns,
    })
}

#[cfg(test)]
#[path = "../tests/decode/convert/mod.rs"]
mod tests;
