use crate::clip::{ClipId, ClipTree};
use crate::instance::{
    UiImageInstance, UiImagePlacement, UiImageSampler, UiImageSource, UiRectInstance,
    UiShadowInstance, UiTextInstance,
};
use crate::paint_list::PaintList;

/// The clips a [`PaintList`] is emitted under.
///
/// The nesting itself lives in the [`ClipTree`]; what the painter adds is the
/// path down it that the walk is currently on.
pub struct UiPainter {
    clips: ClipTree,
    open: Vec<ClipId>,
}

impl UiPainter {
    pub fn new() -> Self {
        Self {
            clips: ClipTree::new(),
            open: Vec::new(),
        }
    }

    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let clip = self.clips.push_rect(self.current_clip(), [x, y, w, h]);
        self.open.push(clip);
    }

    pub fn pop_clip(&mut self) {
        self.open.pop();
    }

    /// The clip the walk is under, which is the root when it is under none.
    pub fn current_clip(&self) -> ClipId {
        self.open.last().copied().unwrap_or(ClipId::ROOT)
    }

    /// Every clip stated so far, to be handed to the draw list the batches
    /// referring to them end up in.
    pub fn clips(&self) -> &ClipTree {
        &self.clips
    }

    pub fn current_scissor(&self) -> Option<[u32; 4]> {
        self.clips.scissor(self.current_clip())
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
        if self.clipped_out([x, y, w, h]) {
            return;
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
        if self.clipped_out([x, y, w, h]) {
            return;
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
        if self.clipped_out([x, y, w, h]) {
            return;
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
        if self.clipped_out([x, y, w, h]) {
            return;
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
        self.clips.clear();
        self.open.clear();
    }

    /// Whether the current clip leaves none of `rect` visible.
    fn clipped_out(&self, rect: [f32; 4]) -> bool {
        match self.clips.rect(self.current_clip()) {
            Some(clip) => intersect_rect(clip, rect).is_none(),
            None => false,
        }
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
