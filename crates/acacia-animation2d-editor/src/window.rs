//! Dockable `2D Skeleton Authoring` editor window (`Window/2D Skeleton
//! Authoring`) connecting:
//! - World View 2D skeletal overlay & tool selection (`SkeletonViewportOverlayState2D`
//!   in `snapshot.extensions`),
//! - off-thread sprite mesh baking (`submit_skin_mesh_bake` / `PollSpriteMeshBake`)
//!   with status and error reporting, and
//! - per-channel `CurveEditor<Bezier2DCurveDomain>` keyframe/Bezier tangent
//!   authoring plus isolated `SkeletalClipPreview2D` scrubbing.

use std::time::Duration;

use acacia_editor_rs::{
    CurveDomain, CurveEdit, CurveEditor, CurvePoint, CurveSurface, Document, EditorContext, EditorGui, EditorWindow,
    EditorWindows, Value, WindowHandle, bind_curve, editor_window, json, menu_item,
};
use acacia_ui_api::{UIEvent, UIPropertyId, UIValue};

use crate::authoring::{
    ChannelKeyEdit2D, ClipChannelDescriptor2D, InspectedAttachment2D, InspectedBone2D, ScalarSpanCurve2D,
};
use crate::curve_domain::{Bezier2DCurveDomain, Bezier2DSpanMode};
use crate::routes::api;

acacia_editor_rs::package_asset!("authoring-2d.html");

const DOCUMENT: &str = "package://acacia-animation2d/authoring-2d.html";
const CURVE_ID: &str = "anim2d-curve";
const CURVE_SIZE: [f32; 2] = [360.0, 140.0];
const CURVE_CAPACITY: usize = 8;
const CURVE_HANDLE_PX: f32 = 10.0;
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const FRAME_STEP_SECONDS: f32 = 1.0 / 30.0;

fn curve_surface() -> CurveSurface {
    CurveSurface {
        id: CURVE_ID.to_owned(),
        size: CURVE_SIZE,
        capacity: CURVE_CAPACITY,
        handle: CURVE_HANDLE_PX,
    }
}

fn placeholder_curve() -> CurveEditor<Bezier2DCurveDomain> {
    CurveEditor::new(
        curve_surface(),
        Bezier2DCurveDomain::new(1.0, [-1.0, 1.0], ""),
        vec![CurvePoint::new(0.0, 0.0, Bezier2DSpanMode::Linear)],
    )
    .expect("valid placeholder 2D curve")
}

fn span_to_domain(span: ScalarSpanCurve2D) -> Bezier2DSpanMode {
    match span {
        ScalarSpanCurve2D::Linear => Bezier2DSpanMode::Linear,
        ScalarSpanCurve2D::Stepped => Bezier2DSpanMode::Stepped,
        ScalarSpanCurve2D::Bezier(h) => Bezier2DSpanMode::Bezier(h),
    }
}

fn domain_to_span(mode: Bezier2DSpanMode) -> ScalarSpanCurve2D {
    match mode {
        Bezier2DSpanMode::Linear => ScalarSpanCurve2D::Linear,
        Bezier2DSpanMode::Stepped => ScalarSpanCurve2D::Stepped,
        Bezier2DSpanMode::Bezier(h) => ScalarSpanCurve2D::Bezier(h),
    }
}

fn typed_text(action: &UIEvent) -> Option<String> {
    if action.event_type() != "input" || action.subject() != UIPropertyId::TEXT.value() {
        return None;
    }
    match &action.as_input()?.value {
        UIValue::Text(s) => Some(s.clone()),
        _ => None,
    }
}

fn is_click(action: &UIEvent) -> bool {
    matches!(action.event_type(), "click" | "command")
}

/// Interactive dockable window for 2D skeleton, skin mesh, curve, and scrub authoring.
pub struct SkeletonAuthoringWindow2D {
    gui: Option<EditorGui<Self>>,
    curve: CurveEditor<Bezier2DCurveDomain>,
    curve_signature: Option<(String, usize, usize)>,
    mode: String,
    node_id: String,
    skeleton_id: String,
    skin_id: String,
    clip_id: String,
    bone_text: String,
    slot_text: String,
    attachment: String,
    vertex_text: String,
    brush_radius: String,
    brush_strength: String,
    key_time: String,
    wireframe: bool,
    tool_status: String,
    bake_sprite: String,
    bake_alpha: String,
    bake_epsilon: String,
    bake_spacing: String,
    bake_ppu: String,
    bake_influences: String,
    bake_status: String,
    bake_error: String,
    channel_cursor: usize,
    channels: Vec<ClipChannelDescriptor2D>,
    clip_duration: f32,
    bones: Vec<InspectedBone2D>,
    attachments: Vec<InspectedAttachment2D>,
    handles_text: [String; 4],
    preview_time: String,
    preview_readout: String,
}

impl Default for SkeletonAuthoringWindow2D {
    fn default() -> Self {
        Self {
            gui: None,
            curve: placeholder_curve(),
            curve_signature: None,
            mode: "inspect".into(),
            node_id: String::new(),
            skeleton_id: String::new(),
            skin_id: String::new(),
            clip_id: String::new(),
            bone_text: "0".into(),
            slot_text: "0".into(),
            attachment: String::new(),
            vertex_text: "0".into(),
            brush_radius: "24.0".into(),
            brush_strength: "0.5".into(),
            key_time: "0.0".into(),
            wireframe: false,
            tool_status: "Ready.".into(),
            bake_sprite: String::new(),
            bake_alpha: "16".into(),
            bake_epsilon: "1.5".into(),
            bake_spacing: "0.0".into(),
            bake_ppu: "16.0".into(),
            bake_influences: "2".into(),
            bake_status: String::new(),
            bake_error: String::new(),
            channel_cursor: 0,
            channels: Vec::new(),
            clip_duration: 1.0,
            bones: Vec::new(),
            attachments: Vec::new(),
            handles_text: ["0.25".into(), "0.0".into(), "0.75".into(), "0.0".into()],
            preview_time: "0.0".into(),
            preview_readout: "No clip preview active.".into(),
        }
    }
}

fn curve_mut(window: &mut SkeletonAuthoringWindow2D) -> &mut CurveEditor<Bezier2DCurveDomain> {
    &mut window.curve
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[editor_window(
    id = "acacia.animation2d.authoring",
    title = "2D Skeleton Authoring",
    category = "Animation",
    dock = "Right",
    opens = [
        ("acacia.animation2d.skeleton2d", "acaciadata", 0),
        ("acacia.animation2d.skin2d", "acaciadata", 0),
        ("acacia.animation2d.animationclip2d", "acaciadata", 0),
    ]
)]
impl EditorWindow for SkeletonAuthoringWindow2D {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), BoxError> {
        window.properties_mut()?.set_update_interval(POLL_INTERVAL)?;
        Ok(())
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        self.bind_text_inputs(gui)?;
        self.bind_tool_buttons(gui)?;
        self.bind_bake_buttons(gui)?;
        self.bind_curve_and_preview(gui)?;
        self.sync_from_session()?;
        self.paint()
    }

    fn on_asset_opened(&mut self, _window: &WindowHandle, asset: &str, path: &str) -> Result<(), BoxError> {
        if path.contains("skin") {
            self.skin_id = asset.to_owned();
        } else if path.contains("clip") || path.contains("anim") {
            self.clip_id = asset.to_owned();
        } else {
            self.skeleton_id = asset.to_owned();
        }
        self.push_tool_config()?;
        self.sync_from_session()?;
        self.paint()
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), BoxError> {
        let _ = self.invoke(api::EDITOR_SESSION_ANIMATION2D_POLL_SPRITE_MESH_BAKE, json!({}));
        self.sync_from_session()?;
        self.paint()
    }
}

impl SkeletonAuthoringWindow2D {
    fn invoke(&self, route: &str, args: Value) -> Result<Value, BoxError> {
        Ok(EditorContext::current()?.invoke(route, args)?)
    }

    fn bind_text_inputs(&self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        type FieldSetter = fn(&mut SkeletonAuthoringWindow2D, String);
        let fields: &[(&str, FieldSetter)] = &[
            ("tool-skeleton", |w, s| w.skeleton_id = s),
            ("tool-skin", |w, s| w.skin_id = s),
            ("tool-clip", |w, s| w.clip_id = s),
            ("tool-node", |w, s| w.node_id = s),
            ("tool-bone", |w, s| w.bone_text = s),
            ("tool-slot", |w, s| w.slot_text = s),
            ("tool-attachment", |w, s| w.attachment = s),
            ("tool-vertex", |w, s| w.vertex_text = s),
            ("tool-brush-radius", |w, s| w.brush_radius = s),
            ("tool-brush-strength", |w, s| w.brush_strength = s),
            ("tool-key-time", |w, s| {
                w.preview_time.clone_from(&s);
                w.key_time = s;
            }),
            ("bake-sprite", |w, s| w.bake_sprite = s),
            ("bake-alpha", |w, s| w.bake_alpha = s),
            ("bake-epsilon", |w, s| w.bake_epsilon = s),
            ("bake-spacing", |w, s| w.bake_spacing = s),
            ("bake-ppu", |w, s| w.bake_ppu = s),
            ("bake-influences", |w, s| w.bake_influences = s),
            ("curve-cx1", |w, s| w.handles_text[0] = s),
            ("curve-cy1", |w, s| w.handles_text[1] = s),
            ("curve-cx2", |w, s| w.handles_text[2] = s),
            ("curve-cy2", |w, s| w.handles_text[3] = s),
            ("preview-time", |w, s| {
                w.key_time.clone_from(&s);
                w.preview_time = s;
            }),
        ];
        for &(id, setter) in fields {
            gui.on_action(id, move |window, _, action| {
                if let Some(val) = typed_text(action) {
                    setter(window, val);
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn bind_tool_buttons(&self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        for (id, mode) in [
            ("tool-mode-inspect", "inspect"),
            ("tool-mode-bone", "bone_move"),
            ("tool-mode-weight", "weight_brush"),
            ("tool-mode-ffd", "ffd_drag"),
        ] {
            gui.on_action(id, move |window, _, action| {
                if is_click(action) {
                    window.mode = mode.to_owned();
                    window.push_tool_config()?;
                    window.sync_from_session()?;
                    window.paint()?;
                }
                Ok(())
            })?;
        }
        gui.on_action("tool-wireframe", |window, _, action| {
            if is_click(action) {
                window.wireframe = !window.wireframe;
                window.push_tool_config()?;
                window.sync_from_session()?;
                window.paint()?;
            }
            Ok(())
        })?;
        gui.on_action("tool-bone-prev", |window, _, action| {
            if is_click(action) {
                window.step_bone(-1)?;
            }
            Ok(())
        })?;
        gui.on_action("tool-bone-next", |window, _, action| {
            if is_click(action) {
                window.step_bone(1)?;
            }
            Ok(())
        })?;
        gui.on_action("tool-attachment-next", |window, _, action| {
            if is_click(action) {
                window.cycle_attachment()?;
            }
            Ok(())
        })?;
        gui.on_action("tool-apply", |window, _, action| {
            if is_click(action) {
                window.push_tool_config()?;
                window.sync_from_session()?;
                window.paint()?;
            }
            Ok(())
        })?;
        gui.on_action("tool-close", |window, _, action| {
            if is_click(action) {
                window.invoke(api::EDITOR_SESSION_ANIMATION2D_CLOSE_AUTHORING_TOOL, json!({}))?;
                window.mode = "inspect".into();
                window.tool_status = "Tool closed.".into();
                window.paint()?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn bind_bake_buttons(&self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        gui.on_action("bake-run", |window, _, action| {
            if is_click(action) {
                window.start_mesh_bake()?;
                window.paint()?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn bind_curve_and_preview(&self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        bind_curve(gui, &curve_surface(), curve_mut, |window, _, edit| {
            window.commit_curve_gesture(edit)
        })?;
        for (id, delta) in [
            ("curve-timeline-prev", -1_isize),
            ("curve-timeline-next", 1),
            ("curve-channel-prev", -1),
            ("curve-channel-next", 1),
        ] {
            gui.on_action(id, move |window, _, action| {
                if is_click(action) && !window.channels.is_empty() {
                    let len = window.channels.len() as isize;
                    window.channel_cursor = (window.channel_cursor as isize + delta).rem_euclid(len) as usize;
                    window.rebuild_curve_from_channel(true);
                    window.paint()?;
                }
                Ok(())
            })?;
        }
        for (id, mode_name) in [("curve-mode-linear", "linear"), ("curve-mode-stepped", "stepped")] {
            gui.on_action(id, move |window, _, action| {
                if is_click(action) {
                    window.apply_selected_key_mode(json!(mode_name))?;
                }
                Ok(())
            })?;
        }
        gui.on_action("curve-mode-bezier", |window, _, action| {
            if is_click(action) {
                window.apply_bezier_handles()?;
            }
            Ok(())
        })?;
        gui.on_action("curve-apply-handles", |window, _, action| {
            if is_click(action) {
                window.apply_bezier_handles()?;
            }
            Ok(())
        })?;
        gui.on_action("preview-step-back", |window, _, action| {
            if is_click(action) {
                window.step_scrub(-FRAME_STEP_SECONDS)?;
            }
            Ok(())
        })?;
        gui.on_action("preview-step-forward", |window, _, action| {
            if is_click(action) {
                window.step_scrub(FRAME_STEP_SECONDS)?;
            }
            Ok(())
        })?;
        gui.on_action("preview-scrub", |window, _, action| {
            if is_click(action) {
                window.scrub_preview()?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn step_bone(&mut self, delta: isize) -> Result<(), BoxError> {
        let count = self.bones.len().max(1) as isize;
        let cur = self.bone_text.trim().parse::<isize>().unwrap_or(0);
        self.bone_text = (cur + delta).rem_euclid(count).to_string();
        self.push_tool_config()?;
        self.sync_from_session()?;
        self.paint()
    }

    fn cycle_attachment(&mut self) -> Result<(), BoxError> {
        if !self.attachments.is_empty() {
            let cur = self
                .attachments
                .iter()
                .position(|a| a.slot.to_string() == self.slot_text.trim() && a.name == self.attachment)
                .map_or(0, |i| (i + 1) % self.attachments.len());
            self.slot_text = self.attachments[cur].slot.to_string();
            self.attachment = self.attachments[cur].name.clone();
            self.push_tool_config()?;
            self.sync_from_session()?;
            self.paint()?;
        }
        Ok(())
    }

    fn push_tool_config(&mut self) -> Result<(), BoxError> {
        let bone = self.bone_text.trim().parse::<u16>().ok();
        let slot = self.slot_text.trim().parse::<u16>().unwrap_or(0);
        let vertex = self.vertex_text.trim().parse::<u16>().unwrap_or(0);
        let radius = self.brush_radius.trim().parse::<f32>().unwrap_or(24.0);
        let strength = self.brush_strength.trim().parse::<f32>().unwrap_or(0.5);
        let ppu = self.bake_ppu.trim().parse::<f32>().unwrap_or(16.0);
        let scrub = self.key_time.trim().parse::<f32>().unwrap_or(0.0);

        let mut args = json!({
            "mode": self.mode,
            "nodeId": self.node_id,
            "skeletonAssetId": self.skeleton_id,
            "skinAssetId": self.skin_id,
            "clipAssetId": self.clip_id,
            "slot": slot,
            "attachment": self.attachment,
            "vertexIndex": vertex,
            "brushRadius": radius,
            "brushStrength": strength,
            "pixelsPerUnit": ppu,
            "showMeshWireframe": self.wireframe,
            "scrubTime": scrub,
        });
        if let Some(b) = bone {
            args["selectedBone"] = json!(b);
        } else {
            args["clearSelectedBone"] = json!(true);
        }
        match self.invoke(api::EDITOR_SESSION_ANIMATION2D_CONFIGURE_AUTHORING_TOOL, args) {
            Ok(_) => self.tool_status = format!("Active mode: {}", self.mode),
            Err(err) => self.tool_status = err.to_string(),
        }
        Ok(())
    }

    fn start_mesh_bake(&mut self) -> Result<(), BoxError> {
        let target_skin = if !self.skin_id.trim().is_empty() {
            self.skin_id.trim().to_owned()
        } else {
            self.skeleton_id.trim().to_owned()
        };
        let slot = self.slot_text.trim().parse::<u16>().unwrap_or(0);
        let alpha = self.bake_alpha.trim().parse::<u8>().unwrap_or(16);
        let eps = self.bake_epsilon.trim().parse::<f32>().unwrap_or(1.5);
        let spacing = self.bake_spacing.trim().parse::<f32>().unwrap_or(0.0);
        let ppu = self.bake_ppu.trim().parse::<f32>().unwrap_or(16.0);
        let inf = self.bake_influences.trim().parse::<usize>().unwrap_or(2);
        let args = json!({
            "skinAssetId": target_skin,
            "slot": slot,
            "attachment": self.attachment.trim(),
            "spriteSource": self.bake_sprite.trim(),
            "alphaThreshold": alpha,
            "simplifyTolerance": eps,
            "interiorGridSpacing": spacing,
            "pixelsPerUnit": ppu,
            "maxInfluences": inf,
        });
        match self.invoke(api::EDITOR_SESSION_ANIMATION2D_START_SPRITE_MESH_BAKE, args) {
            Ok(_) => {
                self.bake_error.clear();
                self.bake_status = "Baking sprite mesh...".into();
            }
            Err(err) => {
                self.bake_status.clear();
                self.bake_error = err.to_string();
            }
        }
        let _ = self.sync_from_session();
        Ok(())
    }

    fn commit_curve_gesture(&mut self, edit: &CurveEdit<Bezier2DSpanMode>) -> Result<(), BoxError> {
        let Some(ch) = self.channels.get(self.channel_cursor).cloned() else {
            return Ok(());
        };
        let keys: Vec<ChannelKeyEdit2D> = edit
            .points
            .iter()
            .enumerate()
            .map(|(idx, pt)| {
                let curve = match pt.interpolation {
                    Bezier2DSpanMode::Bezier(h) => {
                        let next_x = edit.points.get(idx + 1).map_or(pt.x + 1.0, |n| n.x);
                        let clamped = self.curve.domain().clamp_bezier_handles(pt.x, next_x, h).unwrap_or(h);
                        ScalarSpanCurve2D::Bezier(clamped)
                    }
                    other => domain_to_span(other),
                };
                ChannelKeyEdit2D {
                    time: pt.x as f32,
                    value: pt.y as f32,
                    curve,
                }
            })
            .collect();
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_CHANNEL_KEYS,
            json!({
                "assetId": self.clip_id,
                "timelineIndex": ch.timeline_index,
                "channelIndex": ch.channel_index,
                "keys": keys,
            }),
        )?;
        self.sync_from_session()?;
        self.paint()
    }

    fn apply_selected_key_mode(&mut self, curve_arg: Value) -> Result<(), BoxError> {
        let Some(ch) = self.channels.get(self.channel_cursor).cloned() else {
            return Ok(());
        };
        let key_idx = self.curve.selected().unwrap_or(0);
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_KEY_CURVE,
            json!({
                "assetId": self.clip_id,
                "timelineIndex": ch.timeline_index,
                "keyIndex": key_idx,
                "curve": curve_arg,
            }),
        )?;
        self.sync_from_session()?;
        self.rebuild_curve_from_channel(true);
        self.paint()
    }

    fn apply_bezier_handles(&mut self) -> Result<(), BoxError> {
        let parsed = [
            self.handles_text[0].trim().parse::<f32>().unwrap_or(0.25),
            self.handles_text[1].trim().parse::<f32>().unwrap_or(0.0),
            self.handles_text[2].trim().parse::<f32>().unwrap_or(0.75),
            self.handles_text[3].trim().parse::<f32>().unwrap_or(0.0),
        ];
        let key_idx = self.curve.selected().unwrap_or(0);
        let pts = self.curve.points();
        let t0 = pts.get(key_idx).map_or(0.0, |p| p.x);
        let t1 = pts.get(key_idx + 1).map_or(t0 + 1.0, |p| p.x);
        let clamped = self.curve.domain().clamp_bezier_handles(t0, t1, parsed)?;
        let Some(ch) = self.channels.get(self.channel_cursor) else {
            return Ok(());
        };
        let curve_json = if ch.channel_count <= 1 {
            json!(clamped)
        } else {
            let per_ch: Vec<[f32; 4]> = (0..ch.channel_count).map(|_| clamped).collect();
            json!(per_ch)
        };
        self.apply_selected_key_mode(curve_json)
    }

    fn step_scrub(&mut self, delta: f32) -> Result<(), BoxError> {
        let cur = self.preview_time.trim().parse::<f32>().unwrap_or(0.0);
        let next = (cur + delta).clamp(0.0, self.clip_duration.max(0.0));
        self.preview_time = format!("{next:.3}");
        self.key_time.clone_from(&self.preview_time);
        self.scrub_preview()
    }

    fn scrub_preview(&mut self) -> Result<(), BoxError> {
        let time = self.preview_time.trim().parse::<f32>().unwrap_or(0.0).max(0.0);
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SCRUB_CLIP_PREVIEW,
            json!({
                "clipAssetId": self.clip_id,
                "time": time,
            }),
        )?;
        self.sync_from_session()?;
        self.paint()
    }

    fn sync_from_session(&mut self) -> Result<(), BoxError> {
        let state = self.invoke(api::EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE, json!({}))?;
        if state["open"].as_bool() != Some(true) {
            self.push_tool_config()?;
        }
        let state = self.invoke(api::EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE, json!({}))?;
        if let Some(s) = state["skeletonAssetId"].as_str().filter(|s| !s.is_empty()) {
            self.skeleton_id = s.to_owned();
        }
        if let Some(s) = state["skinAssetId"].as_str().filter(|s| !s.is_empty()) {
            self.skin_id = s.to_owned();
        }
        if let Some(s) = state["clipAssetId"].as_str().filter(|s| !s.is_empty()) {
            self.clip_id = s.to_owned();
        }
        if let Some(b) = state["selectedBone"].as_u64() {
            self.bone_text = b.to_string();
        }
        if let Some(slot) = state["slot"].as_u64() {
            self.slot_text = slot.to_string();
        }
        if let Some(att) = state["attachment"].as_str().filter(|s| !s.is_empty()) {
            self.attachment = att.to_owned();
        }
        if let Some(wf) = state["showMeshWireframe"].as_bool() {
            self.wireframe = wf;
        }
        if let Some(st) = state["bakeStatus"].as_str() {
            self.bake_status = st.to_owned();
        }
        if let Some(err) = state["bakeError"].as_str() {
            self.bake_error = err.to_owned();
        }
        if let Some(dur) = state["clipDuration"].as_f64() {
            self.clip_duration = (dur as f32).max(0.001);
        }
        self.bones = serde_json::from_value(state["bones"].clone()).unwrap_or_default();
        self.attachments = serde_json::from_value(state["attachments"].clone()).unwrap_or_default();
        self.channels = serde_json::from_value(state["channels"].clone()).unwrap_or_default();
        if self.channel_cursor >= self.channels.len() {
            self.channel_cursor = 0;
        }
        let scrub_t = state["scrubTime"].as_f64().unwrap_or(0.0) as f32;
        if state["previewActive"].as_bool() == Some(true) {
            let bone_summary = self.bones.first().map_or_else(
                || "no bones".into(),
                |b| format!("{} ({:.2}, {:.2})", b.name, b.world_pos[0], b.world_pos[1]),
            );
            let ffd_count = state["previewFfdOffsets"].as_array().map_or(0, Vec::len);
            self.preview_readout = format!("t={scrub_t:.3}s | {bone_summary} | ffd={ffd_count}");
        } else {
            self.preview_readout = "No clip preview active.".into();
        }
        self.rebuild_curve_from_channel(false);
        Ok(())
    }

    fn rebuild_curve_from_channel(&mut self, force_new_domain: bool) {
        let Some(ch) = self.channels.get(self.channel_cursor) else {
            return;
        };
        let points: Vec<CurvePoint<Bezier2DSpanMode>> = ch
            .keys
            .iter()
            .take(CURVE_CAPACITY)
            .map(|k| CurvePoint::new(f64::from(k.time), f64::from(k.value), span_to_domain(k.curve)))
            .collect();
        if points.is_empty() {
            return;
        }
        let sig = (self.clip_id.clone(), ch.timeline_index, ch.channel_index);
        if !force_new_domain && self.curve_signature.as_ref() == Some(&sig) {
            for pt in &points {
                if !self.curve.domain().interpolations().contains(&pt.interpolation) {
                    return self.rebuild_curve_from_channel(true);
                }
            }
            if self.curve.set_points(points.clone()).is_ok() {
                return;
            }
        }
        let mut min_y = points[0].y;
        let mut max_y = points[0].y;
        for pt in &points {
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
            if let Bezier2DSpanMode::Bezier([_, cy1, _, cy2]) = pt.interpolation {
                min_y = min_y.min(f64::from(cy1)).min(f64::from(cy2));
                max_y = max_y.max(f64::from(cy1)).max(f64::from(cy2));
            }
        }
        let max_t = f64::from(self.clip_duration)
            .max(points.last().map_or(1.0, |p| p.x))
            .max(0.1);
        let pad = ((max_y - min_y).abs() * 0.5).max(2.0);
        let domain = Bezier2DCurveDomain::new(max_t, [min_y - pad, max_y + pad], ch.unit.clone())
            .with_span_modes(points.iter().map(|p| p.interpolation));
        if let Ok(editor) = CurveEditor::new(curve_surface(), domain, points) {
            self.curve = editor;
            self.curve_signature = Some(sig);
        }
    }

    fn paint(&mut self) -> Result<(), BoxError> {
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        let Some(doc) = gui.document()? else {
            return Ok(());
        };
        self.write_bindings(&doc)?;
        doc.set_binding("anim2d-curve-handle", f64::from(CURVE_HANDLE_PX))?;
        doc.set_binding("anim2d-curve-plot-w", f64::from(CURVE_SIZE[0]))?;
        doc.set_binding("anim2d-curve-plot-h", f64::from(CURVE_SIZE[1]))?;
        self.curve.present(&doc)?;
        Ok(())
    }

    fn write_bindings(&self, doc: &Document) -> Result<(), BoxError> {
        let bone_label = self
            .bone_text
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|idx| self.bones.get(idx))
            .map_or_else(|| "none".into(), |b| format!("#{} {}", b.index, b.name));
        let ch_label = self
            .channels
            .get(self.channel_cursor)
            .map_or_else(|| "No scalar channel".into(), |c| c.label.clone());
        let wf_label = if self.wireframe {
            "Wireframe: On"
        } else {
            "Wireframe: Off"
        };

        for (key, val) in [
            ("tool-skeleton", self.skeleton_id.as_str()),
            ("tool-skin", self.skin_id.as_str()),
            ("tool-clip", self.clip_id.as_str()),
            ("tool-node", self.node_id.as_str()),
            ("tool-bone", self.bone_text.as_str()),
            ("tool-bone-label", bone_label.as_str()),
            ("tool-slot", self.slot_text.as_str()),
            ("tool-attachment", self.attachment.as_str()),
            ("tool-vertex", self.vertex_text.as_str()),
            ("tool-brush-radius", self.brush_radius.as_str()),
            ("tool-brush-strength", self.brush_strength.as_str()),
            ("tool-key-time", self.key_time.as_str()),
            ("tool-wireframe-label", wf_label),
            ("tool-status", self.tool_status.as_str()),
            ("bake-sprite", self.bake_sprite.as_str()),
            ("bake-alpha", self.bake_alpha.as_str()),
            ("bake-epsilon", self.bake_epsilon.as_str()),
            ("bake-spacing", self.bake_spacing.as_str()),
            ("bake-ppu", self.bake_ppu.as_str()),
            ("bake-influences", self.bake_influences.as_str()),
            ("bake-status", self.bake_status.as_str()),
            ("bake-error", self.bake_error.as_str()),
            ("curve-channel-label", ch_label.as_str()),
            ("curve-cx1", self.handles_text[0].as_str()),
            ("curve-cy1", self.handles_text[1].as_str()),
            ("curve-cx2", self.handles_text[2].as_str()),
            ("curve-cy2", self.handles_text[3].as_str()),
            ("preview-time", self.preview_time.as_str()),
            ("preview-readout", self.preview_readout.as_str()),
        ] {
            doc.set_binding(key, val)?;
        }
        Ok(())
    }
}

#[menu_item("Window/2D Skeleton Authoring")]
fn open_skeleton_authoring_2d() {
    if let Err(error) = EditorWindows::open::<SkeletonAuthoringWindow2D>() {
        eprintln!("2D Skeleton Authoring window did not open: {error}");
    }
}
