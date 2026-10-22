use super::ScriptState;
use acacia_scripting_core::field_map::element_fixed_size;

impl ScriptState {
    pub(crate) fn interpolation_sample(&self, owned: bool) -> Result<Vec<u8>, String> {
        let mut sample = Vec::new();
        for field in &self.metadata.fields {
            if !field.replication.interpolate || (owned && field.replication.predict) {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            let end =
                start + element_fixed_size(field.type_tag).ok_or("invalid interpolation field")?;
            sample.extend_from_slice(
                self.fields
                    .fixed
                    .get(start..end)
                    .ok_or("invalid interpolation layout")?,
            );
        }
        Ok(sample)
    }

    pub(crate) fn interpolate(
        &mut self,
        older: &[u8],
        newer: &[u8],
        alpha: f64,
        owned: bool,
    ) -> Result<bool, String> {
        if older.len() != newer.len() || !alpha.is_finite() {
            return Err("invalid interpolation sample".into());
        }
        let mut cursor = 0;
        let mut changed = false;
        for field in &self.metadata.fields {
            if !field.replication.interpolate || (owned && field.replication.predict) {
                continue;
            }
            let size = element_fixed_size(field.type_tag).ok_or("invalid interpolation field")?;
            let end = cursor + size;
            let a = older
                .get(cursor..end)
                .ok_or("interpolation layout changed")?;
            let b = newer
                .get(cursor..end)
                .ok_or("interpolation layout changed")?;
            let start = usize::from(field.ecs_offset);
            let destination = self
                .fields
                .fixed
                .get_mut(start..start + size)
                .ok_or("invalid interpolation layout")?;
            let mut blended = [0_u8; 16];
            let value = &mut blended[..size];
            blend(field.type_tag, a, b, alpha.clamp(0.0, 1.0), value);
            changed |= destination != value;
            destination.copy_from_slice(value);
            cursor = end;
        }
        if cursor != newer.len() {
            return Err("interpolation layout changed".into());
        }
        Ok(changed)
    }
}

fn blend(tag: u8, a: &[u8], b: &[u8], alpha: f64, output: &mut [u8]) {
    if alpha == 0.0 {
        output.copy_from_slice(a);
    } else if alpha == 1.0 {
        output.copy_from_slice(b);
    } else if tag == 3 {
        let a = f64::from_le_bytes(a.try_into().unwrap());
        let b = f64::from_le_bytes(b.try_into().unwrap());
        let value = if a.is_finite() && b.is_finite() {
            a * (1.0 - alpha) + b * alpha
        } else {
            b
        };
        output.copy_from_slice(&value.to_le_bytes());
    } else if tag == 11 {
        let read = |bytes: &[u8]| {
            let values = std::array::from_fn(|i| {
                f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
            });
            glam::Quat::from_array(values)
        };
        let a = read(a);
        let b = read(b);
        let valid = |q: glam::Quat| {
            q.is_finite() && q.length_squared().is_finite() && q.length_squared() > f32::EPSILON
        };
        let value = if valid(a) && valid(b) {
            crate::interpolation::Interpolate::lerp_value(
                &a.normalize(),
                &b.normalize(),
                alpha as f32,
            )
        } else {
            b
        };
        for (bytes, value) in output
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(value.to_array())
        {
            *bytes = value.to_le_bytes();
        }
    } else {
        for ((a, b), output) in a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .zip(output.as_chunks_mut::<4>().0)
        {
            let a = f32::from_le_bytes(*a);
            let b = f32::from_le_bytes(*b);
            let value = if a.is_finite() && b.is_finite() {
                crate::interpolation::Interpolate::lerp_value(&a, &b, alpha as f32)
            } else {
                b
            };
            *output = value.to_le_bytes();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/replication/script_state/interpolation/mod.rs"]
mod tests;
