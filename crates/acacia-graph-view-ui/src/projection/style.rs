use super::ProjectedRecord;

pub(crate) fn rect(record: &mut ProjectedRecord, rect: [f32; 4]) {
    rect_fields(record, ["x", "y", "w", "h"], rect);
}

pub(crate) fn rect_fields(record: &mut ProjectedRecord, names: [&str; 4], rect: [f32; 4]) {
    for (name, value) in names.into_iter().zip(rect) {
        record.number(name, finite(value));
    }
}

pub(crate) fn accent(record: &mut ProjectedRecord, rgba: Option<[f32; 4]>) {
    let [r, g, b, a] = rgba.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    record.number("accent_r", finite(r * 255.0));
    record.number("accent_g", finite(g * 255.0));
    record.number("accent_b", finite(b * 255.0));
    record.number("accent_a", finite(a));
}

pub(crate) fn finite(value: f32) -> f32 {
    if value.is_finite() && value != 0.0 { value } else { 0.0 }
}
