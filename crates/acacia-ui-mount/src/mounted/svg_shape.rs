use super::{MountedDom, MountedUIInstance};

/// Parses an SVG `viewBox="min-x min-y width height"` attribute.
///
/// Commas and ASCII whitespace separate the four numbers per SVG 2. Returns
/// `Some([min_x, min_y, width, height])` when all four numbers are finite and
/// `width` / `height` are nonnegative (`0.0` signals an empty viewBox that
/// disables rendering).
pub fn parse_svg_view_box(raw: &str) -> Option<[f32; 4]> {
    let mut parts = raw
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|part| !part.is_empty());
    let min_x = parts.next()?.parse::<f32>().ok()?;
    let min_y = parts.next()?.parse::<f32>().ok()?;
    let width = parts.next()?.parse::<f32>().ok()?;
    let height = parts.next()?.parse::<f32>().ok()?;
    if parts.next().is_some()
        || !min_x.is_finite()
        || !min_y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || width < 0.0
        || height < 0.0
    {
        return None;
    }
    Some([min_x, min_y, width, height])
}

/// Computes `[width, height]` from explicit positive SVG attributes or `viewBox`.
pub(crate) fn svg_intrinsic_size(view: MountedDom<'_>, idx: u32) -> Option<[f32; 2]> {
    if let (Some(w_raw), Some(h_raw)) = (view.value(idx, "width"), view.value(idx, "height"))
        && let (Ok(w), Ok(h)) = (
            w_raw.trim().strip_suffix("px").unwrap_or(w_raw.trim()).parse::<f32>(),
            h_raw.trim().strip_suffix("px").unwrap_or(h_raw.trim()).parse::<f32>(),
        )
        && w.is_finite()
        && h.is_finite()
        && w > 0.0
        && h > 0.0
    {
        return Some([w, h]);
    }
    let vb = parse_svg_view_box(view.value(idx, "viewBox")?)?;
    (vb[2] > 0.0 && vb[3] > 0.0).then_some([vb[2], vb[3]])
}

fn attr_f32(view: MountedDom<'_>, idx: u32, name: &str, default: f32) -> Option<f32> {
    match view.value(idx, name) {
        None => Some(default),
        Some(raw) => {
            let trimmed = raw.trim();
            let numeric = trimmed.strip_suffix("px").unwrap_or(trimmed);
            let value = numeric.parse::<f32>().ok()?;
            value.is_finite().then_some(value)
        }
    }
}

fn has_svg_ancestor(view: MountedDom<'_>, idx: u32) -> bool {
    let mut current = view.parent(idx);
    while let Some(anc) = current {
        if view.node(anc).tag == "svg" {
            return true;
        }
        current = view.parent(anc);
    }
    false
}

/// Converts `<circle>`, `<line>`, and `<rect>` elements inside `<svg>` into
/// equivalent SVG path `d` strings at mount time.
pub(crate) fn synthesize_svg_shape_path(view: MountedDom<'_>, idx: u32) -> Option<String> {
    let tag = view.node(idx).tag.as_str();
    if !matches!(tag, "circle" | "line" | "rect") || !has_svg_ancestor(view, idx) {
        return None;
    }
    match tag {
        "circle" => {
            let cx = attr_f32(view, idx, "cx", 0.0)?;
            let cy = attr_f32(view, idx, "cy", 0.0)?;
            let r = attr_f32(view, idx, "r", 0.0)?;
            if r <= 0.0 {
                return None;
            }
            Some(format!(
                "M {} {cy} A {r} {r} 0 1 0 {} {cy} A {r} {r} 0 1 0 {} {cy} Z",
                cx - r,
                cx + r,
                cx - r,
            ))
        }
        "line" => {
            let x1 = attr_f32(view, idx, "x1", 0.0)?;
            let y1 = attr_f32(view, idx, "y1", 0.0)?;
            let x2 = attr_f32(view, idx, "x2", 0.0)?;
            let y2 = attr_f32(view, idx, "y2", 0.0)?;
            Some(format!("M {x1} {y1} L {x2} {y2}"))
        }
        "rect" => {
            let x = attr_f32(view, idx, "x", 0.0)?;
            let y = attr_f32(view, idx, "y", 0.0)?;
            let width = attr_f32(view, idx, "width", 0.0)?;
            let height = attr_f32(view, idx, "height", 0.0)?;
            if width <= 0.0 || height <= 0.0 {
                return None;
            }
            let rx_raw = attr_f32(view, idx, "rx", 0.0)?;
            if rx_raw <= 0.0 {
                return Some(format!("M {x} {y} H {} V {} H {x} Z", x + width, y + height));
            }
            let rx = rx_raw.min(width * 0.5);
            let ry = rx_raw.min(height * 0.5);
            let right = x + width;
            let bottom = y + height;
            Some(format!(
                "M {} {y} H {} A {rx} {ry} 0 0 1 {right} {} V {} A {rx} {ry} 0 0 1 {} {bottom} \
                 H {} A {rx} {ry} 0 0 1 {x} {} V {} A {rx} {ry} 0 0 1 {} {y} Z",
                x + rx,
                right - rx,
                y + ry,
                bottom - ry,
                right - rx,
                x + rx,
                bottom - ry,
                y + ry,
                x + rx,
            ))
        }
        _ => None,
    }
}

impl MountedUIInstance {
    pub(crate) fn refresh_svg_shape_path(&mut self, idx: u32) {
        let path = synthesize_svg_shape_path(self.view(), idx);
        self.nodes[idx as usize].svg_path = path;
    }

    pub(crate) fn mark_svg_descendants_paint_dirty(&mut self, svg_idx: u32) {
        let mut stack = self.dom.nodes[svg_idx as usize].children.clone();
        while let Some(child) = stack.pop() {
            let tag = self.dom.nodes[child as usize].tag.as_str();
            if matches!(tag, "path" | "circle" | "line" | "rect") {
                self.nodes[child as usize].mark(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
                self.geometry_cache.remove(child);
            }
            stack.extend_from_slice(&self.dom.nodes[child as usize].children);
        }
    }
}
