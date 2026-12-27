//! Dockable `2D Skeleton Authoring` editor window (`Window/2D Skeleton
//! Authoring`) connecting:
//! - World View 2D skeletal overlay & tool selection (`SkeletonViewportOverlayState2D`
//!   in `snapshot.extensions`),
//! - off-thread sprite mesh baking (`submit_skin_mesh_bake` / `PollSpriteMeshBake`)
//!   with status and error reporting, and
//! - paged per-channel `CurveEditor<Bezier2DCurveDomain>` keyframe/Bezier tangent
//!   authoring plus isolated `SkeletalClipPreview2D` scrubbing.

mod curve_controls;

use std::collections::BTreeSet;
use std::time::Duration;

use acacia_editor_rs::{
    CurveEditor, Document, EditorContext, EditorGui, EditorWindow, EditorWindows, Value, WindowHandle, editor_window,
    json, menu_item,
};
use acacia_ui_api::{UIEvent, UIPropertyId, UIValue};

use crate::authoring::{ChannelKeyEdit2D, ClipChannelDescriptor2D, InspectedAttachment2D, InspectedBone2D};
use crate::curve_domain::Bezier2DCurveDomain;
use crate::routes::api;

use self::curve_controls::{CURVE_HANDLE_PX, CURVE_SIZE, placeholder_curve};

acacia_editor_rs::package_asset!("authoring-2d.html");

const DOCUMENT: &str = "package://acacia-animation2d/authoring-2d.html";
const POLL_INTERVAL: Duration = Duration::from_millis(100);

const TOOL_DRAFT_FIELDS: &[&str] = &[
    "tool-skeleton",
    "tool-skin",
    "tool-clip",
    "tool-node",
    "tool-bone",
    "tool-slot",
    "tool-attachment",
    "tool-vertex",
    "tool-brush-radius",
    "tool-brush-strength",
    "tool-key-time",
    "preview-time",
];

fn typed_text(action: &UIEvent) -> Option<String> {
    if action.event_type() != "input" || action.subject() != UIPropertyId::TEXT.value() {
        return None;
    }
    match &action.as_input()?.value {
        UIValue::Text(s) => Some(s.clone()),
        _ => None,
    }
}

pub(super) fn is_click(action: &UIEvent) -> bool {
    matches!(action.event_type(), "click" | "command")
}

/// Interactive dockable window for 2D skeleton, skin mesh, curve, and scrub authoring.
pub struct SkeletonAuthoringWindow2D {
    gui: Option<EditorGui<Self>>,
    pub(super) curve: CurveEditor<Bezier2DCurveDomain>,
    pub(super) curve_signature: Option<(String, usize, usize, usize)>,
    pub(super) curve_window_keys: Vec<ChannelKeyEdit2D>,
    pub(super) curve_key_offset: usize,
    pub(super) dirty_fields: BTreeSet<&'static str>,
    seen_revision: Option<u64>,
    bake_in_flight: bool,
    mode: String,
    node_id: String,
    skeleton_id: String,
    skin_id: String,
    pub(super) clip_id: String,
    bone_text: String,
    slot_text: String,
    attachment: String,
    vertex_text: String,
    brush_radius: String,
    brush_strength: String,
    pub(super) key_time: String,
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
    pub(super) channel_cursor: usize,
    pub(super) channels: Vec<ClipChannelDescriptor2D>,
    pub(super) clip_duration: f32,
    bones: Vec<InspectedBone2D>,
    attachments: Vec<InspectedAttachment2D>,
    pub(super) handles_text: [String; 4],
    pub(super) preview_time: String,
    preview_readout: String,
}

impl Default for SkeletonAuthoringWindow2D {
    fn default() -> Self {
        Self {
            gui: None,
            curve: placeholder_curve(),
            curve_signature: None,
            curve_window_keys: Vec::new(),
            curve_key_offset: 0,
            dirty_fields: BTreeSet::new(),
            seen_revision: None,
            bake_in_flight: false,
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

pub(super) type BoxError = Box<dyn std::error::Error + Send + Sync>;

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
        let initial = self.invoke(api::EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE, json!({}))?;
        if initial["open"].as_bool() != Some(true) {
            let _ = self.invoke(
                api::EDITOR_SESSION_ANIMATION2D_CONFIGURE_AUTHORING_TOOL,
                json!({ "mode": self.mode }),
            );
        }
        self.sync_from_session(true)?;
        self.paint()
    }

    fn on_disable(&mut self, _window: &WindowHandle) -> Result<(), BoxError> {
        self.teardown_session_tool();
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), BoxError> {
        self.teardown_session_tool();
        Ok(())
    }

    fn on_asset_opened(&mut self, _window: &WindowHandle, asset: &str, _path: &str) -> Result<(), BoxError> {
        self.clear_tool_dirty_fields();
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_CONFIGURE_AUTHORING_TOOL,
            json!({ "openedAssetId": asset }),
        )?;
        self.curve_key_offset = 0;
        self.sync_from_session(true)?;
        self.paint()
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), BoxError> {
        if self.bake_in_flight {
            let _ = self.invoke(api::EDITOR_SESSION_ANIMATION2D_POLL_SPRITE_MESH_BAKE, json!({}));
        }
        let args = match self.seen_revision {
            Some(rev) => json!({ "sinceRevision": rev }),
            None => json!({}),
        };
        let state = self.invoke(api::EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE, args)?;
        self.bake_in_flight = state["bakeInFlight"].as_bool() == Some(true);
        if state["unchanged"].as_bool() == Some(true) {
            return Ok(());
        }
        self.apply_inspected_state(&state, false);
        self.paint()
    }
}

impl SkeletonAuthoringWindow2D {
    pub(super) fn invoke(&self, route: &str, args: Value) -> Result<Value, BoxError> {
        Ok(EditorContext::current()?.invoke(route, args)?)
    }

    fn teardown_session_tool(&mut self) {
        let _ = self.invoke(api::EDITOR_SESSION_ANIMATION2D_CLOSE_AUTHORING_TOOL, json!({}));
        self.bake_in_flight = false;
        self.seen_revision = Some(0);
    }

    fn clear_tool_dirty_fields(&mut self) {
        for &id in TOOL_DRAFT_FIELDS {
            self.dirty_fields.remove(id);
        }
    }

    fn write_single_binding(&self, key: &str, value: &str) -> Result<(), BoxError> {
        let Some(gui) = self.gui.as_ref() else {
            return Ok(());
        };
        let Some(doc) = gui.document()? else {
            return Ok(());
        };
        doc.set_binding(key, value)?;
        if key == "tool-key-time" {
            doc.set_binding("preview-time", value)?;
        } else if key == "preview-time" {
            doc.set_binding("tool-key-time", value)?;
        } else if key == "tool-bone" {
            doc.set_binding("tool-bone-label", self.current_bone_label().as_str())?;
        }
        Ok(())
    }

    fn bind_text_inputs(&self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        type FieldSetter = fn(&mut SkeletonAuthoringWindow2D, String);
        let fields: &[(&'static str, FieldSetter)] = &[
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
                    window.dirty_fields.insert(id);
                    if id == "tool-key-time" {
                        window.dirty_fields.insert("preview-time");
                    } else if id == "preview-time" {
                        window.dirty_fields.insert("tool-key-time");
                    }
                    setter(window, val.clone());
                    window.write_single_binding(id, &val)?;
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
            ("tool-mode-ffd", "ffd_drag"),
        ] {
            gui.on_action(id, move |window, _, action| {
                if is_click(action) {
                    window.mode = mode.to_owned();
                    window.apply_tool_and_repaint()?;
                }
                Ok(())
            })?;
        }
        gui.on_action("tool-mode-weight", |window, _, action| {
            if is_click(action) {
                window.mode = "weight_brush".into();
                if !window.dirty_fields.contains("tool-brush-strength")
                    && let Ok(cur) = window.brush_strength.trim().parse::<f32>()
                    && cur < 0.0
                {
                    window.brush_strength = format!("{}", cur.abs());
                }
                window.apply_tool_and_repaint()?;
            }
            Ok(())
        })?;
        gui.on_action("tool-weight-erase", |window, _, action| {
            if is_click(action) {
                window.mode = "weight_brush".into();
                let cur = window.brush_strength.trim().parse::<f32>().unwrap_or(0.5);
                let neg = if cur == 0.0 { -0.5 } else { -cur.abs() };
                window.brush_strength = format!("{neg}");
                window.dirty_fields.insert("tool-brush-strength");
                window.apply_tool_and_repaint()?;
            }
            Ok(())
        })?;
        gui.on_action("tool-wireframe", |window, _, action| {
            if is_click(action) {
                window.wireframe = !window.wireframe;
                window.apply_tool_and_repaint()?;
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
                window.apply_tool_and_repaint()?;
            }
            Ok(())
        })?;
        gui.on_action("tool-close", |window, _, action| {
            if is_click(action) {
                window.teardown_session_tool();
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

    fn apply_tool_and_repaint(&mut self) -> Result<(), BoxError> {
        if self.push_tool_config()? {
            self.sync_from_session(true)?;
        }
        self.paint()
    }

    fn step_bone(&mut self, delta: isize) -> Result<(), BoxError> {
        let count = self.bones.len().max(1) as isize;
        let cur = self.bone_text.trim().parse::<isize>().unwrap_or(0);
        self.bone_text = (cur + delta).rem_euclid(count).to_string();
        self.dirty_fields.insert("tool-bone");
        self.apply_tool_and_repaint()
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
            self.dirty_fields.insert("tool-slot");
            self.dirty_fields.insert("tool-attachment");
            self.apply_tool_and_repaint()?;
        }
        Ok(())
    }

    fn push_tool_config(&mut self) -> Result<bool, BoxError> {
        let skel_changed = self.dirty_fields.contains("tool-skeleton");
        let skin_to_send = if skel_changed && !self.dirty_fields.contains("tool-skin") {
            ""
        } else {
            self.skin_id.as_str()
        };
        let clip_to_send = if skel_changed && !self.dirty_fields.contains("tool-clip") {
            ""
        } else {
            self.clip_id.as_str()
        };
        let att_to_send = if (skel_changed || self.dirty_fields.contains("tool-skin"))
            && !self.dirty_fields.contains("tool-attachment")
        {
            ""
        } else {
            self.attachment.as_str()
        };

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
            "skinAssetId": skin_to_send,
            "clipAssetId": clip_to_send,
            "slot": slot,
            "attachment": att_to_send,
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
            Ok(_) => {
                self.clear_tool_dirty_fields();
                self.tool_status = format!("Active mode: {}", self.mode);
                Ok(true)
            }
            Err(err) => {
                self.tool_status = err.to_string();
                Ok(false)
            }
        }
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
                self.bake_in_flight = true;
                self.bake_error.clear();
                self.bake_status = "Baking sprite mesh...".into();
                let _ = self.sync_from_session(false);
            }
            Err(err) => {
                self.bake_in_flight = false;
                self.bake_status.clear();
                self.bake_error = err.to_string();
            }
        }
        Ok(())
    }

    pub(super) fn sync_from_session(&mut self, force_fields: bool) -> Result<(), BoxError> {
        let state = self.invoke(api::EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE, json!({}))?;
        self.apply_inspected_state(&state, force_fields);
        Ok(())
    }

    fn can_sync_field(&self, field: &'static str, force: bool) -> bool {
        force || !self.dirty_fields.contains(field)
    }

    fn apply_inspected_state(&mut self, state: &Value, force_fields: bool) {
        self.seen_revision = state["revision"].as_u64();
        self.bake_in_flight = state["bakeInFlight"].as_bool() == Some(true);
        if state["open"].as_bool() != Some(true) {
            self.mode = "inspect".into();
            self.tool_status = "Tool closed.".into();
            return;
        }
        if let Some(m) = state["mode"].as_str() {
            self.mode = m.to_owned();
        }
        self.sync_draft_fields_from_state(state, force_fields);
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
            self.curve_key_offset = 0;
        }
        self.update_preview_readout(state);
        self.rebuild_curve_from_channel(false);
    }

    fn sync_draft_fields_from_state(&mut self, state: &Value, force: bool) {
        if self.can_sync_field("tool-skeleton", force)
            && let Some(s) = state["skeletonAssetId"].as_str()
        {
            self.skeleton_id = s.to_owned();
        }
        if self.can_sync_field("tool-skin", force)
            && let Some(s) = state["skinAssetId"].as_str()
        {
            self.skin_id = s.to_owned();
        }
        if self.can_sync_field("tool-clip", force)
            && let Some(s) = state["clipAssetId"].as_str()
        {
            self.clip_id = s.to_owned();
        }
        if self.can_sync_field("tool-node", force)
            && let Some(s) = state["nodeId"].as_str()
        {
            self.node_id = s.to_owned();
        }
        if self.can_sync_field("tool-bone", force)
            && let Some(b) = state["selectedBone"].as_u64()
        {
            self.bone_text = b.to_string();
        }
        if self.can_sync_field("tool-slot", force)
            && let Some(slot) = state["slot"].as_u64()
        {
            self.slot_text = slot.to_string();
        }
        if self.can_sync_field("tool-attachment", force)
            && let Some(att) = state["attachment"].as_str()
        {
            self.attachment = att.to_owned();
        }
        if self.can_sync_field("tool-vertex", force)
            && let Some(vi) = state["vertexIndex"].as_u64()
        {
            self.vertex_text = vi.to_string();
        }
        if self.can_sync_field("tool-brush-radius", force)
            && let Some(r) = state["brushRadius"].as_f64()
        {
            self.brush_radius = format!("{}", r as f32);
        }
        if self.can_sync_field("tool-brush-strength", force)
            && let Some(s) = state["brushStrength"].as_f64()
        {
            self.brush_strength = format!("{}", s as f32);
        }
        if self.can_sync_field("tool-key-time", force)
            && self.can_sync_field("preview-time", force)
            && let Some(t) = state["scrubTime"].as_f64()
        {
            let formatted = format!("{}", t as f32);
            self.key_time.clone_from(&formatted);
            self.preview_time = formatted;
        }
    }

    fn update_preview_readout(&mut self, state: &Value) {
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
    }

    fn current_bone_label(&self) -> String {
        self.bone_text
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|idx| self.bones.get(idx))
            .map_or_else(|| "none".into(), |b| format!("#{} {}", b.index, b.name))
    }

    pub(super) fn paint(&mut self) -> Result<(), BoxError> {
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
        let bone_label = self.current_bone_label();
        let ch_label = self.current_channel_label();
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
