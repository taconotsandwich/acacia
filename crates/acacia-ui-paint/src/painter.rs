use crate::instance::{
    UiImageInstance, UiImagePlacement, UiImageSampler, UiImageSource, UiRectInstance,
    UiShadowInstance, UiTextInstance,
};
use crate::paint_list::PaintList;

pub struct UiPainter {
    clip_stack: Vec<[f32; 4]>,
}

impl UiPainter {
    pub fn new() -> Self {
        Self {
            clip_stack: Vec::new(),
        }
    }

    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let new_clip = [x, y, w, h];
        let effective = if let Some(&parent) = self.clip_stack.last() {
            intersect_rect(parent, new_clip).unwrap_or([0.0, 0.0, 0.0, 0.0])
        } else {
            new_clip
        };
        self.clip_stack.push(effective);
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    pub fn current_scissor(&self) -> Option<[u32; 4]> {
        self.clip_stack.last().map(|clip| {
            [
                clip[0].max(0.0) as u32,
                clip[1].max(0.0) as u32,
                clip[2].max(0.0) as u32,
                clip[3].max(0.0) as u32,
            ]
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_rect(
        &self,
        list: &mut PaintList,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
        corner_radius: f32,
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.rects.push(UiRectInstance::fill(
            [x, y],
            [w, h],
            color,
            [corner_radius; 4],
        ));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_shadow(
        &self,
        list: &mut PaintList,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
        corner_radius: f32,
        blur_radius: f32,
        inset: f32,
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.shadows.push(UiShadowInstance {
            position: [x, y],
            size: [w, h],
            color,
            corner_radius,
            blur_radius,
            inset,
            _padding: 0.0,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_text_glyph(
        &self,
        list: &mut PaintList,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        color: [f32; 4],
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.text.push(UiTextInstance {
            position: [x, y],
            size: [w, h],
            uv_min,
            uv_max,
            color,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit_image(
        &self,
        list: &mut PaintList,
        key: impl Into<String>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        color: [f32; 4],
    ) {
        if color[3] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(clip) = self.clip_stack.last() {
            if intersect_rect(*clip, [x, y, w, h]).is_none() {
                return;
            }
        }
        list.images.push(UiImageInstance {
            source: UiImageSource::Asset(key.into()),
            instance: UiTextInstance {
                position: [x, y],
                size: [w, h],
                uv_min,
                uv_max,
                color,
            },
            placement: UiImagePlacement::Authored,
            // An immediate-mode caller hands paint a quad and its UVs, not a
            // style, so it gets the initial policy.
            sampler: UiImageSampler::default(),
        });
    }

    pub fn reset(&mut self) {
        self.clip_stack.clear();
    }
}

impl Default for UiPainter {
    fn default() -> Self {
        Self::new()
    }
}

fn intersect_rect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let x = a[0].max(b[0]);
    let y = a[1].max(b[1]);
    let r = (a[0] + a[2]).min(b[0] + b[2]);
    let bot = (a[1] + a[3]).min(b[1] + b[3]);
    if r > x && bot > y {
        Some([x, y, r - x, bot - y])
    } else {
        None
    }
}

#[cfg(test)]
#[path = "tests/painter/mod.rs"]
mod tests;
