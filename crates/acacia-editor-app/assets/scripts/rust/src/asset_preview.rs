use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        assets::selected_asset,
        preview::{asset_preview_context, source_preview},
    },
    state::EditorPanelSnapshot,
};
use acacia_editor_host::{
    session_thread::SessionHandle,
    sprite_preview::{
        SpritePreviewGuides, format_sprite_border, format_sprite_pivot, image_preview_dimensions,
        parse_sprite_preview_guides,
    },
};
use acacia_ui_api::{UIEvent, UIPointerButton};
use acacia_ui_controls::preview::{Context, Event, Preview};
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::element_layout_rect;

use crate::presentation::{self, shown};

const SPRITE_PIVOT_HIT_PX: f32 = 8.0;
const SPRITE_BORDER_HIT_PX: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpritePreviewHandle {
    Pivot,
    BorderLeft,
    BorderRight,
    BorderBottom,
    BorderTop,
}

#[derive(Clone, Debug, PartialEq)]
struct SpritePreviewTarget {
    asset_id: String,
    project_path: String,
    asset_path: String,
    import_sha: String,
    image_size: [f32; 2],
    guides: SpritePreviewGuides,
}

#[derive(Clone, Debug, PartialEq)]
struct SpritePreviewDrag {
    asset_id: String,
    handle: SpritePreviewHandle,
    image_size: [f32; 2],
    start_guides: SpritePreviewGuides,
    current_guides: SpritePreviewGuides,
}

/// Drawn image rectangle `[origin_x, origin_y, drawn_w, drawn_h]` in preview-local
/// logical coordinates under `object-fit: contain`, `scale`, and `pan`.
pub fn sprite_preview_image_rect(viewport: [f32; 2], image: [f32; 2], scale: f32, pan: [f32; 2]) -> Option<[f32; 4]> {
    if !scale.is_finite()
        || scale <= 0.0
        || viewport.iter().chain(image.iter()).any(|v| !v.is_finite() || *v <= 0.0)
        || pan.iter().any(|v| !v.is_finite())
    {
        return None;
    }
    let fit = (viewport[0] / image[0]).min(viewport[1] / image[1]) * scale;
    let drawn_w = image[0] * fit;
    let drawn_h = image[1] * fit;
    let origin_x = (viewport[0] - drawn_w) / 2.0 + pan[0];
    let origin_y = (viewport[1] - drawn_h) / 2.0 + pan[1];
    Some([origin_x, origin_y, drawn_w, drawn_h])
}

/// Map preview-local pointer coordinates into source image pixel coordinates
/// `(img_x, img_y)` with top-left origin `(0, 0)`.
pub fn sprite_preview_pointer_to_image(
    point: [f32; 2],
    viewport: [f32; 2],
    image: [f32; 2],
    scale: f32,
    pan: [f32; 2],
) -> Option<[f32; 2]> {
    let [ox, oy, dw, dh] = sprite_preview_image_rect(viewport, image, scale, pan)?;
    Some([(point[0] - ox) / dw * image[0], (point[1] - oy) / dh * image[1]])
}

/// Hit-test a preview-local pointer press against the pivot handle first (within
/// 8 logical px), then against the four 9-slice border lines (within 6 logical px).
pub fn sprite_preview_hit_test(
    point: [f32; 2],
    viewport: [f32; 2],
    image: [f32; 2],
    scale: f32,
    pan: [f32; 2],
    guides: SpritePreviewGuides,
) -> Option<SpritePreviewHandle> {
    let [ox, oy, dw, dh] = sprite_preview_image_rect(viewport, image, scale, pan)?;
    let px = ox + guides.pivot[0].clamp(0.0, 1.0) * dw;
    let py = oy + (1.0 - guides.pivot[1].clamp(0.0, 1.0)) * dh;
    if (point[0] - px).hypot(point[1] - py) <= SPRITE_PIVOT_HIT_PX {
        return Some(SpritePreviewHandle::Pivot);
    }

    let in_x_span = point[0] >= ox - SPRITE_BORDER_HIT_PX && point[0] <= ox + dw + SPRITE_BORDER_HIT_PX;
    let in_y_span = point[1] >= oy - SPRITE_BORDER_HIT_PX && point[1] <= oy + dh + SPRITE_BORDER_HIT_PX;
    if !in_x_span || !in_y_span {
        return None;
    }

    let fit_x = dw / image[0];
    let fit_y = dh / image[1];
    let x_left = ox + guides.border[0].clamp(0.0, image[0]) * fit_x;
    let x_right = ox + (image[0] - guides.border[2].clamp(0.0, image[0])) * fit_x;
    let y_top = oy + guides.border[3].clamp(0.0, image[1]) * fit_y;
    let y_bottom = oy + (image[1] - guides.border[1].clamp(0.0, image[1])) * fit_y;

    let candidates = [
        (SpritePreviewHandle::BorderLeft, (point[0] - x_left).abs()),
        (SpritePreviewHandle::BorderRight, (point[0] - x_right).abs()),
        (SpritePreviewHandle::BorderBottom, (point[1] - y_bottom).abs()),
        (SpritePreviewHandle::BorderTop, (point[1] - y_top).abs()),
    ];
    candidates
        .into_iter()
        .filter(|(_, dist)| *dist <= SPRITE_BORDER_HIT_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(handle, _)| handle)
}

/// Apply one dragged source-image pixel position to `start`, clamping 9-slice
/// borders to whole pixels (`left + right <= w`, `bottom + top <= h`) and pivot
/// coordinates to `[0.0..=1.0]`.
pub fn sprite_preview_apply_drag(
    handle: SpritePreviewHandle,
    img_point: [f32; 2],
    image: [f32; 2],
    start: SpritePreviewGuides,
) -> SpritePreviewGuides {
    let w = image[0].max(1.0);
    let h = image[1].max(1.0);
    let mut next = start;
    match handle {
        SpritePreviewHandle::Pivot => {
            next.pivot = [
                (img_point[0] / w).clamp(0.0, 1.0),
                (1.0 - img_point[1] / h).clamp(0.0, 1.0),
            ];
        }
        SpritePreviewHandle::BorderLeft => {
            let right = start.border[2].round().clamp(0.0, w);
            let left = img_point[0].round().clamp(0.0, (w - right).max(0.0));
            next.border[0] = left;
            next.border[2] = right;
        }
        SpritePreviewHandle::BorderRight => {
            let left = start.border[0].round().clamp(0.0, w);
            let right = (w - img_point[0]).round().clamp(0.0, (w - left).max(0.0));
            next.border[0] = left;
            next.border[2] = right;
        }
        SpritePreviewHandle::BorderBottom => {
            let top = start.border[3].round().clamp(0.0, h);
            let bottom = (h - img_point[1]).round().clamp(0.0, (h - top).max(0.0));
            next.border[1] = bottom;
            next.border[3] = top;
        }
        SpritePreviewHandle::BorderTop => {
            let bottom = start.border[1].round().clamp(0.0, h);
            let top = img_point[1].round().clamp(0.0, (h - bottom).max(0.0));
            next.border[1] = bottom;
            next.border[3] = top;
        }
    }
    next
}

#[derive(Clone, Default)]
pub struct AssetPreview {
    control: Preview,
    bounds: [f32; 4],
    selectable: bool,
    has_image: bool,
    skeleton: bool,
    hovered: Option<u64>,
    sprite: Option<SpritePreviewTarget>,
    sprite_drag: Option<SpritePreviewDrag>,
}

impl AssetPreview {
    pub fn observe(&mut self, doc: &Document<'_>) -> bool {
        let bounds = doc
            .get_element_by_id("asset-preview-input")
            .filter(|el| el.check_visibility(shown()))
            .and_then(|el| element_layout_rect(&el))
            .map(|rect| [rect.x, rect.y, rect.width, rect.height])
            .unwrap_or_default();
        let changed = self.bounds != bounds;
        self.bounds = bounds;
        if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
            self.cancel();
        }
        changed
    }

    /// Where the preview's input stands in its window: x, y, width, height.
    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub fn scale(&self) -> f32 {
        self.control.scale
    }

    pub fn pan(&self) -> [f32; 2] {
        self.control.pan
    }

    pub fn cancel(&mut self) {
        self.control.last = None;
        self.control.dragged = false;
        self.hovered = None;
        self.sprite_drag = None;
    }

    pub fn input(
        &mut self,
        frames: &acacia_window::WindowInputFrames,
        windows: Option<&acacia_window::Windows>,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        // Slint's preview keeps a drag across a focus change and zooms on the
        // wheel at any time, mid-drag too.
        let window = acacia_core::engine::window_id_from_raw(self.hovered?);
        let frame = frames.get(window)?;
        let travel = crate::wheel::travel(frame, windows, window)[1];
        if travel == 0.0 {
            return None;
        }
        // Every line up zooms in a step, the way Slint's preview takes a wheel,
        // whether or not the window it is in has the keyboard.
        let lines = travel / acacia_window::WindowWheelUnit::LINE;
        Some(self.transition(Event::Zoom(1.12f32.powf(lines)), session))
    }

    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if event.authored_id() == "asset-preview-input" {
            if event.event_type() == "pointerenter" {
                self.hovered = Some(event.window().value());
            } else if event.event_type() == "pointerleave" {
                self.hovered = None;
            }
            if let Some(result) = self.handle_sprite_drag(event, session) {
                return Some(result);
            }
        }
        let transition = if event.event_type() == "command" {
            match event.authored_id() {
                "preview-zoom-in" => Event::Zoom(1.12),
                "preview-zoom-out" => Event::Zoom(1.0 / 1.12),
                "preview-reset" => Event::Reset,
                _ => return None,
            }
        } else if event.authored_id() == "asset-preview-input" {
            match event.event_type() {
                "pointercancel" | "blur" => Event::Cancel,
                kind => {
                    let pointer = event.as_pointer()?;
                    let point = [pointer.client_x - self.bounds[0], pointer.client_y - self.bounds[1]];
                    match kind {
                        "pointerdown" if pointer.button == UIPointerButton::Primary => Event::Press(point),
                        "pointerup" if pointer.button == UIPointerButton::Primary => Event::Release(point),
                        "pointermove" => Event::Move(point),
                        _ => return None,
                    }
                }
            }
        } else {
            return None;
        };
        Some(self.transition(transition, session))
    }

    fn handle_sprite_drag(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if self.sprite_drag.is_some() {
            match event.event_type() {
                "pointercancel" | "blur" => {
                    self.sprite_drag = None;
                    return Some(Ok(()));
                }
                "pointermove" => {
                    let pointer = event.as_pointer()?;
                    let point = [pointer.client_x - self.bounds[0], pointer.client_y - self.bounds[1]];
                    self.update_sprite_drag(point);
                    return Some(Ok(()));
                }
                "pointerup" => {
                    let pointer = event.as_pointer()?;
                    if pointer.button != UIPointerButton::Primary {
                        return None;
                    }
                    let point = [pointer.client_x - self.bounds[0], pointer.client_y - self.bounds[1]];
                    self.update_sprite_drag(point);
                    let drag = self.sprite_drag.take()?;
                    return Some(self.commit_sprite_drag(drag, session));
                }
                _ => return None,
            }
        }
        if event.event_type() != "pointerdown" || !self.has_image || self.skeleton {
            return None;
        }
        let pointer = event.as_pointer()?;
        if pointer.button != UIPointerButton::Primary {
            return None;
        }
        let target = self.sprite.as_ref()?;
        let point = [pointer.client_x - self.bounds[0], pointer.client_y - self.bounds[1]];
        let handle = sprite_preview_hit_test(
            point,
            [self.bounds[2], self.bounds[3]],
            target.image_size,
            self.control.scale,
            self.control.pan,
            target.guides,
        )?;
        self.sprite_drag = Some(SpritePreviewDrag {
            asset_id: target.asset_id.clone(),
            handle,
            image_size: target.image_size,
            start_guides: target.guides,
            current_guides: target.guides,
        });
        Some(Ok(()))
    }

    fn update_sprite_drag(&mut self, point: [f32; 2]) {
        let Some(drag) = self.sprite_drag.as_mut() else {
            return;
        };
        let Some(img_point) = sprite_preview_pointer_to_image(
            point,
            [self.bounds[2], self.bounds[3]],
            drag.image_size,
            self.control.scale,
            self.control.pan,
        ) else {
            return;
        };
        drag.current_guides = sprite_preview_apply_drag(drag.handle, img_point, drag.image_size, drag.start_guides);
    }

    fn commit_sprite_drag(
        &mut self,
        drag: SpritePreviewDrag,
        session: &SessionHandle,
    ) -> Result<(), crate::actions::ShellActionError> {
        if drag.current_guides == drag.start_guides {
            return Ok(());
        }
        let (field_key, formatted) = match drag.handle {
            SpritePreviewHandle::Pivot => ("/sprite/pivot", format_sprite_pivot(drag.current_guides.pivot)),
            SpritePreviewHandle::BorderLeft
            | SpritePreviewHandle::BorderRight
            | SpritePreviewHandle::BorderBottom
            | SpritePreviewHandle::BorderTop => ("/sprite/border", format_sprite_border(drag.current_guides.border)),
        };
        if let Some(target) = self.sprite.as_mut().filter(|target| target.asset_id == drag.asset_id) {
            target.guides = drag.current_guides;
        }
        let asset_id = drag.asset_id;
        session
            .command(move |session| session.set_asset_field(&asset_id, field_key, &formatted))
            .map(crate::actions::result)
            .unwrap_or_else(|| Err(crate::actions::ShellActionError::refused("Editor session has stopped.")))
    }

    fn transition(
        &mut self,
        transition: Event,
        session: &SessionHandle,
    ) -> Result<(), crate::actions::ShellActionError> {
        if !self.has_image {
            return Ok(());
        }
        if self.skeleton
            && let Event::Move(point) = &transition
        {
            if let Some(last) = self.control.last {
                let dx = point[0] - last[0];
                let dy = point[1] - last[1];
                self.control.last = Some(*point);
                self.control.dragged |= dx != 0.0 || dy != 0.0;
                session.with_services(move |services| services.render().orbit_asset_preview(dx, dy));
            }
            return Ok(());
        }
        let image = session
            .with_services(|services| services.render().asset_preview_size())
            .unwrap_or_default();
        let identity = self.control.identity.clone();
        let pick = self.control.transition(
            transition,
            &Context {
                identity: &identity,
                viewport: [self.bounds[2], self.bounds[3]],
                image: [image.0 as f32, image.1 as f32],
                selectable: self.selectable,
            },
        );
        if let Some(point) = pick
            && let Some(id) = session
                .with_services(move |services| services.render().pick_asset_preview_element(point))
                .flatten()
        {
            return session
                .command(move |session| session.select_asset_structure_row(&id))
                .map(crate::actions::result)
                .unwrap_or_else(|| Err(crate::actions::ShellActionError::refused("Editor session has stopped.")));
        }
        Ok(())
    }

    pub fn publish(&mut self, doc: &Document<'_>, snapshot: &EditorPanelSnapshot, skeleton: bool) {
        let structure = AssetStructurePanel::from_snapshot(snapshot);
        let (label, detail, message, has_preview) = asset_preview_context(snapshot, &structure);
        let asset = selected_asset(snapshot);
        let source = asset.and_then(|asset| source_preview(snapshot, asset));
        self.selectable = asset.is_some_and(|asset| structure.authorable && structure.asset_id == asset.id);
        self.skeleton = skeleton || snapshot.skeleton_inspection.is_some();
        self.has_image = has_preview && source.is_none();
        self.sync_sprite_target(snapshot, asset);
        let identity = asset.map(|asset| asset.id.as_str()).unwrap_or_default();
        self.control.transition(
            Event::Sync,
            &Context {
                identity,
                viewport: [self.bounds[2], self.bounds[3]],
                image: [0.0; 2],
                selectable: self.selectable,
            },
        );
        for (key, value) in [
            // Slint's header names the asset only while it has a preview.
            ("preview-label", if has_preview { label.as_str() } else { "" }),
            ("preview-detail", detail.as_str()),
            ("preview-message", message.as_str()),
            (
                "preview-empty-message",
                if detail.is_empty() {
                    "Select a structured asset to preview."
                } else {
                    detail.as_str()
                },
            ),
            ("preview-source", source.as_deref().unwrap_or_default()),
        ] {
            presentation::text(doc, key, value);
        }
        for (key, value) in [
            ("preview-ui", self.selectable),
            ("preview-skeleton", snapshot.skeleton_inspection.is_some()),
            ("preview-info", !detail.is_empty() || !message.is_empty()),
            ("preview-image", self.has_image),
            ("preview-source-visible", source.is_some()),
            ("preview-empty", !has_preview),
            // Zoom In stays enabled, as in Slint; the control caps the scale.
            ("preview-zoom-out", self.control.scale > 1.0),
        ] {
            presentation::flag(doc, key, value);
        }
        presentation::text(
            doc,
            "preview-scale",
            &format!("{}%", (self.control.scale * 100.0).round() as u32),
        );
        let size = [self.bounds[2] * self.control.scale, self.bounds[3] * self.control.scale];
        let rect = [
            (self.bounds[2] - size[0]) / 2.0 + self.control.pan[0],
            (self.bounds[3] - size[1]) / 2.0 + self.control.pan[1],
            size[0],
            size[1],
        ];
        presentation::rect(doc, "asset-preview", rect);
    }

    fn sync_sprite_target(&mut self, snapshot: &EditorPanelSnapshot, asset: Option<&acacia_editor::state::AssetEntry>) {
        let Some(asset) = asset.filter(|_| self.has_image && !self.skeleton) else {
            self.sprite = None;
            self.sprite_drag = None;
            return;
        };
        let Some(guides) = parse_sprite_preview_guides(asset) else {
            self.sprite = None;
            self.sprite_drag = None;
            return;
        };
        let cached_size = self
            .sprite
            .as_ref()
            .filter(|prev| {
                prev.asset_id == asset.id
                    && prev.project_path == snapshot.project_path
                    && prev.asset_path == asset.path
                    && prev.import_sha == asset.import_action_sha256
            })
            .map(|prev| prev.image_size);
        let image_size = cached_size.or_else(|| {
            image_preview_dimensions(&snapshot.project_path, &asset.path).map(|(w, h)| [w as f32, h as f32])
        });
        let Some(image_size) = image_size else {
            self.sprite = None;
            self.sprite_drag = None;
            return;
        };
        if self.sprite_drag.as_ref().is_some_and(|drag| drag.asset_id != asset.id) {
            self.sprite_drag = None;
        }
        self.sprite = Some(SpritePreviewTarget {
            asset_id: asset.id.clone(),
            project_path: snapshot.project_path.clone(),
            asset_path: asset.path.clone(),
            import_sha: asset.import_action_sha256.clone(),
            image_size,
            guides,
        });
    }
}

#[cfg(test)]
#[path = "tests/asset_preview.rs"]
mod tests;
