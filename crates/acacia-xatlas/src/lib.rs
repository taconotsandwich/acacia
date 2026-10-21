use std::{ffi::c_void, ptr::NonNull};

mod math;

#[derive(Debug, Clone, PartialEq)]
pub struct Atlas {
    pub uvs: Vec<[f32; 2]>,
    pub vertex_sources: Vec<u32>,
    pub indices: Vec<u32>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GenerateError {
    #[error("lightmap UV generation needs finite, nondegenerate indexed triangles")]
    InvalidMesh,
    #[error("lightmap UV resolution must be 16..=4096 and padding less than half the resolution")]
    InvalidOptions,
    #[error("xatlas could not parameterize and pack the mesh")]
    Parameterization,
    #[error("xatlas returned invalid UVs or vertex references")]
    InvalidOutput,
}

#[repr(C)]
#[derive(Default)]
struct NativeInfo {
    vertex_count: u32,
    index_count: u32,
    width: u32,
    height: u32,
}

unsafe extern "C" {
    fn acacia_xatlas_generate(
        positions: *const f32,
        vertex_count: u32,
        indices: *const u32,
        index_count: u32,
        padding: u32,
        resolution: u32,
        result: *mut *mut c_void,
        info: *mut NativeInfo,
    ) -> i32;
    fn acacia_xatlas_copy(
        handle: *const c_void,
        uvs: *mut f32,
        vertex_sources: *mut u32,
        indices: *mut u32,
    );
    fn acacia_xatlas_destroy(handle: *mut c_void);
}

struct NativeAtlas(NonNull<c_void>);

impl Drop for NativeAtlas {
    fn drop(&mut self) {
        // SAFETY: This handle was returned by generate and has one owner.
        unsafe { acacia_xatlas_destroy(self.0.as_ptr()) };
    }
}

pub fn generate(
    positions: &[[f32; 3]],
    indices: &[u32],
    padding_texels: u32,
    resolution: u32,
) -> Result<Atlas, GenerateError> {
    if !(16..=4096).contains(&resolution) || padding_texels >= resolution / 2 {
        return Err(GenerateError::InvalidOptions);
    }
    let vertex_count = u32::try_from(positions.len()).map_err(|_| GenerateError::InvalidMesh)?;
    let index_count = u32::try_from(indices.len()).map_err(|_| GenerateError::InvalidMesh)?;
    if positions.is_empty()
        || indices.is_empty()
        || !indices.len().is_multiple_of(3)
        || positions.iter().flatten().any(|value| !value.is_finite())
        || indices.iter().any(|&index| index >= vertex_count)
    {
        return Err(GenerateError::InvalidMesh);
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in positions {
        for axis in 0..3 {
            min[axis] = min[axis].min(f64::from(point[axis]));
            max[axis] = max[axis].max(f64::from(point[axis]));
        }
    }
    let scale = (0..3).map(|axis| max[axis] - min[axis]).fold(0.0, f64::max);
    if scale == 0.0 {
        return Err(GenerateError::InvalidMesh);
    }
    let normalized: Vec<[f32; 3]> = positions
        .iter()
        .map(|point| {
            std::array::from_fn(|axis| ((f64::from(point[axis]) - min[axis]) / scale) as f32)
        })
        .collect();
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|i| normalized[i as usize]);
        let ab: [f64; 3] = std::array::from_fn(|i| f64::from(b[i]) - f64::from(a[i]));
        let ac: [f64; 3] = std::array::from_fn(|i| f64::from(c[i]) - f64::from(a[i]));
        if (0..3).all(|i| ab[(i + 1) % 3] * ac[(i + 2) % 3] == ab[(i + 2) % 3] * ac[(i + 1) % 3]) {
            return Err(GenerateError::InvalidMesh);
        }
    }
    let mut info = NativeInfo::default();
    let mut handle = std::ptr::null_mut();
    // SAFETY: Arrays are contiguous, counts fit u32, and output pointers are writable.
    let status = unsafe {
        acacia_xatlas_generate(
            normalized.as_ptr().cast(),
            vertex_count,
            indices.as_ptr(),
            index_count,
            padding_texels,
            resolution,
            &mut handle,
            &mut info,
        )
    };
    if status != 0 {
        return Err(GenerateError::Parameterization);
    }
    let handle = NativeAtlas(NonNull::new(handle).ok_or(GenerateError::InvalidOutput)?);
    if info.index_count != index_count
        || info.vertex_count == 0
        || info.width == 0
        || info.height == 0
    {
        return Err(GenerateError::InvalidOutput);
    }
    let mut atlas = Atlas {
        uvs: vec![[0.0; 2]; info.vertex_count as usize],
        vertex_sources: vec![0; info.vertex_count as usize],
        indices: vec![0; indices.len()],
        width: info.width,
        height: info.height,
    };
    // SAFETY: All buffers have the lengths reported by the live atlas handle.
    unsafe {
        acacia_xatlas_copy(
            handle.0.as_ptr(),
            atlas.uvs.as_mut_ptr().cast(),
            atlas.vertex_sources.as_mut_ptr(),
            atlas.indices.as_mut_ptr(),
        )
    };
    for uv in &mut atlas.uvs {
        uv[0] /= info.width as f32;
        uv[1] /= info.height as f32;
    }
    if atlas
        .uvs
        .iter()
        .flatten()
        .any(|uv| !uv.is_finite() || !(0.0..=1.0).contains(uv))
        || atlas
            .vertex_sources
            .iter()
            .any(|&source| source >= vertex_count)
        || atlas
            .indices
            .iter()
            .any(|&index| index >= info.vertex_count)
    {
        return Err(GenerateError::InvalidOutput);
    }
    for (triangle, original) in atlas
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .zip(indices.as_chunks::<3>().0)
    {
        if triangle
            .iter()
            .zip(original)
            .any(|(&index, &source)| atlas.vertex_sources[index as usize] != source)
        {
            return Err(GenerateError::InvalidOutput);
        }
        let [a, b, c] =
            [triangle[0], triangle[1], triangle[2]].map(|i| atlas.uvs[i as usize].map(f64::from));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area == 0.0 {
            return Err(GenerateError::InvalidOutput);
        }
    }
    Ok(atlas)
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
