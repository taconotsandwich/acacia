use acacia_video::{CropRect, DisplayGeometry, FramePayload, Rotation, VideoFrame};

const MAGIC: &[u8; 8] = b"ACVREF01";
const MAX_REFERENCE_FRAMES: usize = 10_000;
const MAX_PLANE_BYTES: usize = 256 * 1024 * 1024;

pub(super) struct Reference {
    pub(super) frames: Vec<ReferenceFrame>,
}

pub(super) struct ReferenceFrame {
    pub(super) pts: f64,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) geometry: DisplayGeometry,
    pub(super) planes: [Vec<u8>; 3],
}

pub(super) fn encode(frames: &[VideoFrame]) -> Result<Vec<u8>, String> {
    let frame_count = u32::try_from(frames.len())
        .map_err(|_| format!("{} reference frames do not fit the format", frames.len()))?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(MAGIC.len() + 4)
        .map_err(|_| "allocate reference header".to_owned())?;
    output.extend_from_slice(MAGIC);
    put_u32(&mut output, frame_count);
    for frame in frames {
        encode_frame(&mut output, frame)?;
    }
    Ok(output)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Reference, String> {
    let mut input = Input::new(bytes);
    if input.take(MAGIC.len())? != MAGIC {
        return Err("reference magic does not match".to_owned());
    }
    let frame_count = input.u32()? as usize;
    if frame_count > MAX_REFERENCE_FRAMES {
        return Err(format!(
            "reference declares {frame_count} frames, limit is {MAX_REFERENCE_FRAMES}"
        ));
    }
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(frame_count)
        .map_err(|_| format!("allocate {frame_count} reference frames"))?;
    for _ in 0..frame_count {
        frames.push(decode_frame(&mut input)?);
    }
    if !input.remaining().is_empty() {
        return Err(format!(
            "reference has {} trailing bytes",
            input.remaining().len()
        ));
    }
    Ok(Reference { frames })
}

pub(super) fn tight_planes(frame: &VideoFrame) -> Result<[Vec<u8>; 3], String> {
    let FramePayload::Yuv420Planar(planes) = &frame.payload else {
        return Err("frame payload is not planar YUV 4:2:0".to_owned());
    };
    let width = frame.width as usize;
    let height = frame.height as usize;
    let chroma_width = width.div_ceil(2);
    let chroma_height = height.div_ceil(2);
    Ok([
        tight_plane(&planes.y, planes.y_stride, width, height, "Y")?,
        tight_plane(
            &planes.u,
            planes.uv_stride,
            chroma_width,
            chroma_height,
            "U",
        )?,
        tight_plane(
            &planes.v,
            planes.uv_stride,
            chroma_width,
            chroma_height,
            "V",
        )?,
    ])
}

fn encode_frame(output: &mut Vec<u8>, frame: &VideoFrame) -> Result<(), String> {
    output.extend_from_slice(&frame.pts.to_bits().to_le_bytes());
    put_u32(output, frame.width);
    put_u32(output, frame.height);
    output.push(rotation_code(frame.geometry.rotation));
    output.push(u8::from(frame.geometry.mirrored));
    for value in [
        frame.geometry.crop.x,
        frame.geometry.crop.y,
        frame.geometry.crop.width,
        frame.geometry.crop.height,
        frame.geometry.pixel_aspect_ratio,
    ] {
        put_u32(output, value.to_bits());
    }
    let planes = tight_planes(frame)?;
    let widths = [
        frame.width as usize,
        (frame.width as usize).div_ceil(2),
        (frame.width as usize).div_ceil(2),
    ];
    for (plane, row_width) in planes.iter().zip(widths) {
        encode_plane(output, plane, row_width)?;
    }
    Ok(())
}

fn decode_frame(input: &mut Input<'_>) -> Result<ReferenceFrame, String> {
    let pts = f64::from_bits(input.u64()?);
    let width = input.u32()?;
    let height = input.u32()?;
    if width == 0 || height == 0 {
        return Err(format!("reference frame has invalid size {width}x{height}"));
    }
    let rotation = decode_rotation(input.u8()?)?;
    let mirrored = match input.u8()? {
        0 => false,
        1 => true,
        value => return Err(format!("reference mirror flag is {value}, expected 0 or 1")),
    };
    let crop = CropRect {
        x: f32::from_bits(input.u32()?),
        y: f32::from_bits(input.u32()?),
        width: f32::from_bits(input.u32()?),
        height: f32::from_bits(input.u32()?),
    };
    let pixel_aspect_ratio = f32::from_bits(input.u32()?);
    let luma_width = width as usize;
    let luma_height = height as usize;
    let chroma_width = luma_width.div_ceil(2);
    let chroma_height = luma_height.div_ceil(2);
    let planes = [
        decode_plane(input, luma_width, luma_height)?,
        decode_plane(input, chroma_width, chroma_height)?,
        decode_plane(input, chroma_width, chroma_height)?,
    ];
    Ok(ReferenceFrame {
        pts,
        width,
        height,
        geometry: DisplayGeometry {
            rotation,
            mirrored,
            crop,
            pixel_aspect_ratio,
        },
        planes,
    })
}

fn encode_plane(output: &mut Vec<u8>, plane: &[u8], row_width: usize) -> Result<(), String> {
    if row_width == 0 || !plane.len().is_multiple_of(row_width) {
        return Err(format!(
            "reference plane length {} is not whole rows of {row_width}",
            plane.len()
        ));
    }
    let mut residuals = Vec::new();
    residuals
        .try_reserve_exact(plane.len())
        .map_err(|_| format!("allocate {} predictive samples", plane.len()))?;
    for row in plane.chunks_exact(row_width) {
        let mut previous = 0u8;
        for sample in row {
            residuals.push(sample.wrapping_sub(previous));
            previous = *sample;
        }
    }
    let encoded = rle_encode(&residuals)?;
    put_u32(
        output,
        u32::try_from(plane.len())
            .map_err(|_| format!("reference plane has {} bytes", plane.len()))?,
    );
    put_u32(
        output,
        u32::try_from(encoded.len())
            .map_err(|_| format!("compressed reference plane has {} bytes", encoded.len()))?,
    );
    output.extend_from_slice(&encoded);
    Ok(())
}

fn decode_plane(input: &mut Input<'_>, row_width: usize, height: usize) -> Result<Vec<u8>, String> {
    let raw_len = input.u32()? as usize;
    let expected_len = row_width
        .checked_mul(height)
        .ok_or_else(|| format!("reference plane dimensions {row_width}x{height} overflow"))?;
    if raw_len != expected_len {
        return Err(format!(
            "reference plane declares {raw_len} pixels, dimensions require {expected_len}"
        ));
    }
    if raw_len > MAX_PLANE_BYTES {
        return Err(format!(
            "reference plane declares {raw_len} pixels, limit is {MAX_PLANE_BYTES}"
        ));
    }
    let encoded_len = input.u32()? as usize;
    let encoded = input.take(encoded_len)?;
    let mut plane = rle_decode(encoded, raw_len)?;
    for row in plane.chunks_exact_mut(row_width) {
        let mut previous = 0u8;
        for residual in row {
            *residual = previous.wrapping_add(*residual);
            previous = *residual;
        }
    }
    Ok(plane)
}

fn tight_plane(
    padded: &[u8],
    stride: usize,
    width: usize,
    height: usize,
    name: &str,
) -> Result<Vec<u8>, String> {
    if stride < width {
        return Err(format!(
            "plane {name} stride {stride} is smaller than row width {width}"
        ));
    }
    let length = width
        .checked_mul(height)
        .ok_or_else(|| format!("plane {name} dimensions {width}x{height} overflow"))?;
    let mut tight = Vec::new();
    tight
        .try_reserve_exact(length)
        .map_err(|_| format!("allocate {length} pixels for plane {name}"))?;
    for row in 0..height {
        let start = row
            .checked_mul(stride)
            .ok_or_else(|| format!("plane {name} row offset overflow"))?;
        let end = start
            .checked_add(width)
            .ok_or_else(|| format!("plane {name} row end overflow"))?;
        let samples = padded.get(start..end).ok_or_else(|| {
            format!(
                "plane {name} has {} bytes, row {row} needs {start}..{end}",
                padded.len()
            )
        })?;
        tight.extend_from_slice(samples);
    }
    Ok(tight)
}

fn rle_encode(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(input.len().div_ceil(2))
        .map_err(|_| "allocate compressed reference plane".to_owned())?;
    let mut position = 0;
    while position < input.len() {
        let run = run_length(input, position, 130);
        if run >= 3 {
            output.push(0x80 | u8::try_from(run - 3).expect("run length is at most 130"));
            output.push(input[position]);
            position += run;
            continue;
        }
        let literal_start = position;
        position += run;
        while position < input.len() && position - literal_start < 128 {
            let next_run = run_length(input, position, 130);
            if next_run >= 3 {
                break;
            }
            let remaining = 128 - (position - literal_start);
            position += next_run.min(remaining);
        }
        let literal_len = position - literal_start;
        output.push(u8::try_from(literal_len - 1).expect("literal length is at most 128"));
        output.extend_from_slice(&input[literal_start..position]);
    }
    Ok(output)
}

fn rle_decode(input: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(expected_len)
        .map_err(|_| format!("allocate {expected_len} decoded reference pixels"))?;
    let mut position = 0;
    while position < input.len() {
        let control = input[position];
        position += 1;
        if control & 0x80 != 0 {
            let length = usize::from(control & 0x7f) + 3;
            let value = *input
                .get(position)
                .ok_or_else(|| "compressed run has no sample".to_owned())?;
            position += 1;
            if output.len().saturating_add(length) > expected_len {
                return Err("compressed run exceeds declared plane length".to_owned());
            }
            output.resize(output.len() + length, value);
        } else {
            let length = usize::from(control) + 1;
            let end = position
                .checked_add(length)
                .ok_or_else(|| "compressed literal length overflows".to_owned())?;
            let literal = input
                .get(position..end)
                .ok_or_else(|| "compressed literal is truncated".to_owned())?;
            if output.len().saturating_add(length) > expected_len {
                return Err("compressed literal exceeds declared plane length".to_owned());
            }
            output.extend_from_slice(literal);
            position = end;
        }
    }
    if output.len() != expected_len {
        return Err(format!(
            "compressed plane produced {} pixels, expected {expected_len}",
            output.len()
        ));
    }
    Ok(output)
}

fn run_length(input: &[u8], start: usize, limit: usize) -> usize {
    let Some(value) = input.get(start) else {
        return 0;
    };
    input[start..]
        .iter()
        .take(limit)
        .take_while(|candidate| *candidate == value)
        .count()
}

fn rotation_code(rotation: Rotation) -> u8 {
    match rotation {
        Rotation::None => 0,
        Rotation::Cw90 => 1,
        Rotation::Cw180 => 2,
        Rotation::Cw270 => 3,
    }
}

fn decode_rotation(code: u8) -> Result<Rotation, String> {
    match code {
        0 => Ok(Rotation::None),
        1 => Ok(Rotation::Cw90),
        2 => Ok(Rotation::Cw180),
        3 => Ok(Rotation::Cw270),
        _ => Err(format!("reference rotation code {code} is invalid")),
    }
}

fn put_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

struct Input<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Input<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| "reference offset overflows".to_owned())?;
        let value = self.bytes.get(self.position..end).ok_or_else(|| {
            format!(
                "reference ends at {}, need bytes {}..{end}",
                self.bytes.len(),
                self.position
            )
        })?;
        self.position = end;
        Ok(value)
    }

    fn u8(&mut self) -> Result<u8, String> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        self.take(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().expect("four bytes were requested")))
    }

    fn u64(&mut self) -> Result<u64, String> {
        self.take(8)
            .map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight bytes were requested")))
    }

    fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.position..]
    }
}
