//! Pure model, route client, validation diagnostics and DOM projection for the
//! `acacia.animation.RagdollMapping3D` component inspector.

use std::collections::{HashMap, HashSet};

use acacia_editor_protocol::routes::api as core_api;
use acacia_editor_rs::{Document, EditorDomError, PropertyValue};
use acacia_ui_api::{UIBindingWrite, UICollectionField, UICollectionKey, UICollectionRecord};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::routes::api as animation_api;

pub(crate) const COMPONENT_KEY: &str = "acacia.animation.RagdollMapping3D";
const FIELD_RECOVERY_ROOT_BONE: &str = "RecoveryRootBone";
const FIELD_BONES: &str = "Bones";
const ROW_BONE_INDEX: &str = "BoneIndex";
const ROW_BODY: &str = "Body";
const ROW_PHYSICS_WEIGHT: &str = "PhysicsWeight";

#[derive(Debug, thiserror::Error)]
pub(crate) enum RagdollInspectorError {
    #[error("{0}")]
    Route(String),
    #[error("Cannot read {subject}: {source}")]
    Decode {
        subject: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("{0}")]
    Dom(#[from] EditorDomError),
}

/// One skeleton bone reported by `Animation.SkeletonBones`.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub(crate) struct SkeletonBoneOption {
    pub index: u16,
    pub name: String,
    pub parent: Option<u16>,
}

/// Outcome of querying the inspected node's imported skeleton bones.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SkeletonBonesState {
    Available(Vec<SkeletonBoneOption>),
    Unavailable(String),
    Refused(String),
}

/// One authored row of `RagdollMapping3D.Bones`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RagdollRowData {
    pub bone_index: u16,
    pub body: String,
    pub physics_weight: f32,
}

/// One selectable world node for a ragdoll row's `Body` field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WorldNodeOption {
    pub id: String,
    pub label: String,
}

/// Snapshot of the inspected `RagdollMapping3D` component, its node's skeleton
/// bones and the world's candidate body nodes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RagdollInspectorSnapshot {
    pub node: String,
    pub recovery_root_bone: u16,
    pub rows: Vec<RagdollRowData>,
    pub skeleton: SkeletonBonesState,
    pub world_nodes: Vec<WorldNodeOption>,
}

/// Interactive state of one mounted `RagdollMapping3D` inspector section.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RagdollInspectorModel {
    pub snapshot: RagdollInspectorSnapshot,
    pub selected_row: Option<usize>,
    pub edit_error: Option<String>,
}

#[derive(Deserialize)]
struct SkeletonBonesWire {
    status: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    bones: Vec<SkeletonBoneOption>,
}

#[derive(Deserialize)]
struct WorldNodeWire {
    node: String,
    name: String,
    #[serde(default)]
    children: Vec<String>,
}

impl RagdollInspectorModel {
    pub(crate) fn empty(node: impl Into<String>) -> Self {
        Self {
            snapshot: RagdollInspectorSnapshot {
                node: node.into(),
                recovery_root_bone: 0,
                rows: Vec::new(),
                skeleton: SkeletonBonesState::Unavailable("no_skeleton_ref".into()),
                world_nodes: Vec::new(),
            },
            selected_row: None,
            edit_error: None,
        }
    }

    /// Reads the component values, skeleton bones and world nodes through
    /// `invoke` and keeps `selected_row` in bounds.
    pub(crate) fn refresh(
        &mut self,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let snapshot = read_snapshot(&self.snapshot.node, invoke)?;
        self.apply_snapshot(snapshot);
        Ok(())
    }

    pub(crate) fn apply_snapshot(&mut self, snapshot: RagdollInspectorSnapshot) {
        let row_count = snapshot.rows.len();
        self.snapshot = snapshot;
        self.selected_row = match self.selected_row {
            Some(index) if index < row_count => Some(index),
            _ if row_count > 0 => Some(0),
            _ => None,
        };
    }

    pub(crate) fn select_row(&mut self, row: usize) {
        if row < self.snapshot.rows.len() {
            self.selected_row = Some(row);
            self.edit_error = None;
        }
    }

    pub(crate) fn add_row(
        &mut self,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        self.edit_error = None;
        invoke(
            core_api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
            json!({
                "node": self.snapshot.node,
                "componentType": COMPONENT_KEY,
                "path": FIELD_BONES,
                "op": "insert",
            }),
        )
        .map_err(RagdollInspectorError::Route)?;
        self.refresh(invoke)?;
        if !self.snapshot.rows.is_empty() {
            self.selected_row = Some(self.snapshot.rows.len() - 1);
        }
        Ok(())
    }

    pub(crate) fn remove_row(
        &mut self,
        row: usize,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        if row >= self.snapshot.rows.len() {
            return Ok(());
        }
        self.edit_error = None;
        invoke(
            core_api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
            json!({
                "node": self.snapshot.node,
                "componentType": COMPONENT_KEY,
                "path": FIELD_BONES,
                "op": "remove",
                "index": row,
            }),
        )
        .map_err(RagdollInspectorError::Route)?;
        self.selected_row = match self.selected_row {
            Some(selected) if selected > row => Some(selected - 1),
            Some(selected) if selected == row => Some(row.saturating_sub(1)),
            other => other,
        };
        self.refresh(invoke)
    }

    pub(crate) fn move_row(
        &mut self,
        from: usize,
        delta: isize,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let len = self.snapshot.rows.len();
        let Some(to) = from.checked_add_signed(delta).filter(|&to| to < len) else {
            return Ok(());
        };
        if from == to {
            return Ok(());
        }
        self.edit_error = None;
        invoke(
            core_api::EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
            json!({
                "node": self.snapshot.node,
                "componentType": COMPONENT_KEY,
                "path": FIELD_BONES,
                "op": "move",
                "from": from,
                "to": to,
            }),
        )
        .map_err(RagdollInspectorError::Route)?;
        self.selected_row = Some(to);
        self.refresh(invoke)
    }

    pub(crate) fn set_recovery_root_from_option(
        &mut self,
        option_index: i64,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let options = self.bone_options(self.snapshot.recovery_root_bone);
        let Some(index) = usize::try_from(option_index).ok() else {
            return Ok(());
        };
        let Some((bone_index, _)) = options.get(index) else {
            return Ok(());
        };
        self.set_recovery_root_bone(*bone_index, invoke)
    }

    pub(crate) fn set_recovery_root_text(
        &mut self,
        raw: &str,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        match parse_bone_index(raw) {
            Ok(bone_index) => self.set_recovery_root_bone(bone_index, invoke),
            Err(message) => {
                self.edit_error = Some(message);
                Ok(())
            }
        }
    }

    pub(crate) fn set_recovery_root_bone(
        &mut self,
        bone_index: u16,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        self.edit_error = None;
        set_property(
            &self.snapshot.node,
            FIELD_RECOVERY_ROOT_BONE,
            PropertyValue::int(i64::from(bone_index)),
            invoke,
        )?;
        self.refresh(invoke)
    }

    pub(crate) fn set_selected_bone_from_option(
        &mut self,
        option_index: i64,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let Some(row_index) = self.selected_row else {
            return Ok(());
        };
        let Some(row) = self.snapshot.rows.get(row_index) else {
            return Ok(());
        };
        let options = self.bone_options(row.bone_index);
        let Some(index) = usize::try_from(option_index).ok() else {
            return Ok(());
        };
        let Some((bone_index, _)) = options.get(index) else {
            return Ok(());
        };
        self.set_row_bone(row_index, *bone_index, invoke)
    }

    pub(crate) fn set_selected_bone_text(
        &mut self,
        raw: &str,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let Some(row_index) = self.selected_row else {
            return Ok(());
        };
        match parse_bone_index(raw) {
            Ok(bone_index) => self.set_row_bone(row_index, bone_index, invoke),
            Err(message) => {
                self.edit_error = Some(message);
                Ok(())
            }
        }
    }

    pub(crate) fn set_row_bone(
        &mut self,
        row: usize,
        bone_index: u16,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        if row >= self.snapshot.rows.len() {
            return Ok(());
        }
        self.edit_error = None;
        set_property(
            &self.snapshot.node,
            &format!("{FIELD_BONES}[{row}].{ROW_BONE_INDEX}"),
            PropertyValue::int(i64::from(bone_index)),
            invoke,
        )?;
        self.refresh(invoke)
    }

    pub(crate) fn set_selected_body_from_option(
        &mut self,
        option_index: i64,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let Some(row_index) = self.selected_row else {
            return Ok(());
        };
        let Some(row) = self.snapshot.rows.get(row_index) else {
            return Ok(());
        };
        let options = self.body_options(&row.body);
        let Some(index) = usize::try_from(option_index).ok() else {
            return Ok(());
        };
        let Some(option) = options.get(index) else {
            return Ok(());
        };
        self.set_row_body(row_index, &option.id, invoke)
    }

    pub(crate) fn set_row_body(
        &mut self,
        row: usize,
        node_id: &str,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        if row >= self.snapshot.rows.len() {
            return Ok(());
        }
        self.edit_error = None;
        set_property(
            &self.snapshot.node,
            &format!("{FIELD_BONES}[{row}].{ROW_BODY}"),
            PropertyValue::node(node_id, None),
            invoke,
        )?;
        self.refresh(invoke)
    }

    pub(crate) fn set_selected_weight_text(
        &mut self,
        raw: &str,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        let Some(row_index) = self.selected_row else {
            return Ok(());
        };
        match parse_physics_weight(raw) {
            Ok(weight) => self.set_row_weight(row_index, weight, invoke),
            Err(message) => {
                self.edit_error = Some(message);
                Ok(())
            }
        }
    }

    pub(crate) fn set_row_weight(
        &mut self,
        row: usize,
        weight: f32,
        invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
    ) -> Result<(), RagdollInspectorError> {
        if row >= self.snapshot.rows.len() {
            return Ok(());
        }
        self.edit_error = None;
        set_property(
            &self.snapshot.node,
            &format!("{FIELD_BONES}[{row}].{ROW_PHYSICS_WEIGHT}"),
            PropertyValue::float(f64::from(weight)),
            invoke,
        )?;
        self.refresh(invoke)
    }

    pub(crate) fn has_skeleton(&self) -> bool {
        matches!(self.snapshot.skeleton, SkeletonBonesState::Available(ref bones) if !bones.is_empty())
    }

    pub(crate) fn bone_options(&self, current: u16) -> Vec<(u16, String)> {
        let SkeletonBonesState::Available(bones) = &self.snapshot.skeleton else {
            return Vec::new();
        };
        let mut options: Vec<(u16, String)> = bones
            .iter()
            .map(|bone| (bone.index, format!("{}: {}", bone.index, bone.name)))
            .collect();
        if !bones.is_empty() && !bones.iter().any(|bone| bone.index == current) {
            options.push((current, format!("{current} (missing)")));
        }
        options
    }

    pub(crate) fn body_options(&self, current: &str) -> Vec<WorldNodeOption> {
        let mut options = Vec::with_capacity(self.snapshot.world_nodes.len() + 2);
        options.push(WorldNodeOption {
            id: String::new(),
            label: "(None)".into(),
        });
        for node in &self.snapshot.world_nodes {
            if node.id != self.snapshot.node {
                options.push(node.clone());
            }
        }
        if !current.is_empty() && !options.iter().any(|option| option.id == current) {
            let label = if current == self.snapshot.node {
                let name = self
                    .snapshot
                    .world_nodes
                    .iter()
                    .find(|node| node.id == current)
                    .map_or(current, |node| node.label.as_str());
                format!("{name} (controller)")
            } else {
                format!("{current} (missing)")
            };
            options.push(WorldNodeOption {
                id: current.to_owned(),
                label,
            });
        }
        options
    }

    pub(crate) fn bone_label(&self, index: u16) -> String {
        match &self.snapshot.skeleton {
            SkeletonBonesState::Available(bones) => bones.iter().find(|bone| bone.index == index).map_or_else(
                || format!("#{index} (missing)"),
                |bone| format!("#{index} {}", bone.name),
            ),
            SkeletonBonesState::Unavailable(_) | SkeletonBonesState::Refused(_) => format!("#{index}"),
        }
    }

    pub(crate) fn body_label(&self, id: &str) -> String {
        if id.is_empty() {
            return "(None)".into();
        }
        if let Some(node) = self.snapshot.world_nodes.iter().find(|node| node.id == id) {
            if id == self.snapshot.node {
                format!("{} (controller)", node.label)
            } else {
                node.label.clone()
            }
        } else {
            format!("{id} (missing)")
        }
    }

    /// Concise validation and skeleton-availability summary shown at the bottom
    /// of the inspector section.
    pub(crate) fn status_message(&self) -> Option<String> {
        let mut notes = Vec::new();
        if let Some(error) = &self.edit_error {
            notes.push(error.clone());
        }
        match &self.snapshot.skeleton {
            SkeletonBonesState::Available(bones) if bones.is_empty() => {
                notes.push("Assigned skeleton has no bones.".into());
            }
            SkeletonBonesState::Available(bones) => {
                let bone_count = bones.len();
                if usize::from(self.snapshot.recovery_root_bone) >= bone_count {
                    notes.push(format!(
                        "Recovery root bone #{} is outside the skeleton.",
                        self.snapshot.recovery_root_bone
                    ));
                }
                for (index, row) in self.snapshot.rows.iter().enumerate() {
                    if usize::from(row.bone_index) >= bone_count {
                        notes.push(format!(
                            "Row {}: bone #{} is outside the skeleton.",
                            index + 1,
                            row.bone_index
                        ));
                    }
                }
            }
            SkeletonBonesState::Unavailable(_) => {
                notes.push("Attach and assign a SkeletonRef to choose bones by name.".into());
            }
            SkeletonBonesState::Refused(detail) => {
                notes.push(format!("Skeleton unavailable: {detail}"));
            }
        }
        let mut seen_bones = HashSet::new();
        let mut seen_bodies = HashSet::new();
        let mut valid_recovery_root = false;
        let known_nodes: HashSet<&str> = self.snapshot.world_nodes.iter().map(|node| node.id.as_str()).collect();
        for (index, row) in self.snapshot.rows.iter().enumerate() {
            let number = index + 1;
            if !row.physics_weight.is_finite() || !(0.0..=1.0).contains(&row.physics_weight) {
                notes.push(format!("Row {number}: physics weight must be in [0, 1]."));
            }
            if row.body.is_empty() {
                notes.push(format!("Row {number}: assign a rigid body node."));
            } else if row.body == self.snapshot.node {
                notes.push(format!("Row {number}: body cannot be the controller node."));
            } else if !known_nodes.is_empty() && !known_nodes.contains(row.body.as_str()) {
                notes.push(format!("Row {number}: body node '{}' was not found.", row.body));
            } else if !seen_bodies.insert(row.body.as_str()) {
                notes.push(format!("Body {} is mapped more than once.", self.body_label(&row.body)));
            }
            if !seen_bones.insert(row.bone_index) {
                notes.push(format!(
                    "Bone {} is mapped more than once.",
                    self.bone_label(row.bone_index)
                ));
            }
            if row.bone_index == self.snapshot.recovery_root_bone && row.physics_weight > 0.0 {
                valid_recovery_root = true;
            }
        }
        if !self.snapshot.rows.is_empty() && !valid_recovery_root {
            notes.push(format!(
                "Recovery root {} must match a mapped bone with weight > 0.",
                self.bone_label(self.snapshot.recovery_root_bone)
            ));
        }
        if notes.is_empty() { None } else { Some(notes.join("\n")) }
    }

    /// Writes the full inspector state into the mounted `ragdoll-mapping.html`
    /// DOM document.
    pub(crate) fn paint(&self, doc: &Document) -> Result<(), RagdollInspectorError> {
        let has_skeleton = self.has_skeleton();
        let recovery_options = self.bone_options(self.snapshot.recovery_root_bone);
        let recovery_index = recovery_options
            .iter()
            .position(|(bone, _)| *bone == self.snapshot.recovery_root_bone)
            .map_or(-1_i64, |index| index as i64);
        doc.replace_collection("ragdoll-recovery-options", &option_records(&recovery_options))?;

        let row_records: Vec<UICollectionRecord> = self
            .snapshot
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let class = if self.selected_row == Some(index) {
                    "is-selected"
                } else {
                    ""
                };
                UICollectionRecord::new(
                    UICollectionKey::Integer(index as i64),
                    vec![
                        UICollectionField::new("class", class),
                        UICollectionField::new("bone", self.bone_label(row.bone_index)),
                        UICollectionField::new("body", self.body_label(&row.body)),
                        UICollectionField::new("weight", format_weight(row.physics_weight)),
                    ],
                )
            })
            .collect();
        doc.replace_collection("ragdoll-rows", &row_records)?;

        let selected = self
            .selected_row
            .and_then(|index| self.snapshot.rows.get(index).map(|row| (index, row)));
        let (bone_options, bone_index, bone_raw, body_options, body_index, weight_raw, editor_title) =
            if let Some((index, row)) = selected {
                let bone_options = self.bone_options(row.bone_index);
                let bone_index = bone_options
                    .iter()
                    .position(|(bone, _)| *bone == row.bone_index)
                    .map_or(-1_i64, |pos| pos as i64);
                let body_options = self.body_options(&row.body);
                let body_index = body_options
                    .iter()
                    .position(|option| option.id == row.body)
                    .map_or(0_i64, |pos| pos as i64);
                (
                    bone_options,
                    bone_index,
                    row.bone_index.to_string(),
                    body_options,
                    body_index,
                    format_weight(row.physics_weight),
                    format!("Row {}", index + 1),
                )
            } else {
                (
                    Vec::new(),
                    -1_i64,
                    String::new(),
                    Vec::new(),
                    -1_i64,
                    String::new(),
                    String::new(),
                )
            };
        doc.replace_collection("ragdoll-bone-options", &option_records(&bone_options))?;
        doc.replace_collection("ragdoll-body-options", &world_option_records(&body_options))?;

        let status = self.status_message();
        let writes = vec![
            UIBindingWrite::new("ragdoll-has-skeleton", has_skeleton),
            UIBindingWrite::new("ragdoll-recovery-index", recovery_index),
            UIBindingWrite::new("ragdoll-recovery-raw", self.snapshot.recovery_root_bone.to_string()),
            UIBindingWrite::new("ragdoll-row-count", format!("Bones ({})", self.snapshot.rows.len())),
            UIBindingWrite::new("ragdoll-has-rows", !self.snapshot.rows.is_empty()),
            UIBindingWrite::new("ragdoll-has-selection", selected.is_some()),
            UIBindingWrite::new("ragdoll-row-editor-title", editor_title),
            UIBindingWrite::new("ragdoll-row-bone-index", bone_index),
            UIBindingWrite::new("ragdoll-row-bone-raw", bone_raw),
            UIBindingWrite::new("ragdoll-row-body-index", body_index),
            UIBindingWrite::new("ragdoll-row-weight-raw", weight_raw),
            UIBindingWrite::new("ragdoll-has-status", status.is_some()),
            UIBindingWrite::new("ragdoll-status", status.unwrap_or_default()),
        ];
        doc.apply_bindings(&writes)?;
        Ok(())
    }
}

pub(crate) fn read_snapshot(
    node: &str,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
) -> Result<RagdollInspectorSnapshot, RagdollInspectorError> {
    let recovery_value = get_property(node, FIELD_RECOVERY_ROOT_BONE, invoke)?;
    let recovery_root_bone = parse_u16_property(&recovery_value);
    let bones_value = get_property(node, FIELD_BONES, invoke)?;
    let rows = parse_rows_property(&bones_value);
    let skeleton = read_skeleton_bones(node, invoke)?;
    let world_nodes = read_world_nodes(invoke)?;
    Ok(RagdollInspectorSnapshot {
        node: node.to_owned(),
        recovery_root_bone,
        rows,
        skeleton,
        world_nodes,
    })
}

fn get_property(
    node: &str,
    path: &str,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
) -> Result<PropertyValue, RagdollInspectorError> {
    let raw = invoke(
        core_api::EDITOR_SESSION_INSPECTOR_GET_VALUE,
        json!({
            "node": node,
            "componentType": COMPONENT_KEY,
            "path": path,
        }),
    )
    .map_err(RagdollInspectorError::Route)?;
    serde_json::from_value(raw).map_err(|source| RagdollInspectorError::Decode {
        subject: "inspector property",
        source,
    })
}

fn set_property(
    node: &str,
    path: &str,
    value: PropertyValue,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
) -> Result<(), RagdollInspectorError> {
    invoke(
        core_api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        json!({
            "node": node,
            "componentType": COMPONENT_KEY,
            "path": path,
            "value": value,
        }),
    )
    .map_err(RagdollInspectorError::Route)?;
    Ok(())
}

fn read_skeleton_bones(
    node: &str,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
) -> Result<SkeletonBonesState, RagdollInspectorError> {
    let raw = invoke(
        animation_api::EDITOR_SESSION_ANIMATION_SKELETON_BONES,
        json!({ "node": node }),
    )
    .map_err(RagdollInspectorError::Route)?;
    let reply: SkeletonBonesWire = serde_json::from_value(raw).map_err(|source| RagdollInspectorError::Decode {
        subject: "skeleton bones",
        source,
    })?;
    Ok(match reply.status.as_str() {
        "ok" => SkeletonBonesState::Available(reply.bones),
        "none" => SkeletonBonesState::Unavailable(reply.reason.unwrap_or_else(|| "none".into())),
        _ => SkeletonBonesState::Refused(
            reply
                .detail
                .or(reply.reason)
                .unwrap_or_else(|| "Skeleton could not be read.".into()),
        ),
    })
}

fn read_world_nodes(
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
) -> Result<Vec<WorldNodeOption>, RagdollInspectorError> {
    let raw =
        invoke(core_api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES, json!({})).map_err(RagdollInspectorError::Route)?;
    let roots: Vec<WorldNodeWire> = serde_json::from_value(raw).map_err(|source| RagdollInspectorError::Decode {
        subject: "root world nodes",
        source,
    })?;
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    let mut collected = Vec::new();
    for root in roots {
        collect_world_node(root, None, &mut visited, &mut collected, invoke)?;
    }
    for (_, name, _) in &collected {
        *name_counts.entry(name.clone()).or_insert(0) += 1;
    }
    for (id, name, path) in collected {
        let label = if name_counts.get(&name).copied().unwrap_or(0) > 1 {
            path
        } else {
            name
        };
        out.push(WorldNodeOption { id, label });
    }
    Ok(out)
}

fn collect_world_node(
    node: WorldNodeWire,
    prefix: Option<&str>,
    visited: &mut HashSet<String>,
    out: &mut Vec<(String, String, String)>,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value, String>,
) -> Result<(), RagdollInspectorError> {
    if !visited.insert(node.node.clone()) {
        return Ok(());
    }
    let display = if node.name.trim().is_empty() {
        node.node.clone()
    } else {
        node.name
    };
    let path = match prefix {
        Some(parent) => format!("{parent} / {display}"),
        None => display.clone(),
    };
    let has_children = !node.children.is_empty();
    let node_id = node.node;
    out.push((node_id.clone(), display, path.clone()));
    if !has_children {
        return Ok(());
    }
    let raw = invoke(
        core_api::EDITOR_SESSION_WORLD_NODES_GET_CHILDREN,
        json!({ "node": node_id }),
    )
    .map_err(RagdollInspectorError::Route)?;
    let children: Vec<WorldNodeWire> = serde_json::from_value(raw).map_err(|source| RagdollInspectorError::Decode {
        subject: "child world nodes",
        source,
    })?;
    for child in children {
        collect_world_node(child, Some(&path), visited, out, invoke)?;
    }
    Ok(())
}

fn parse_u16_property(value: &PropertyValue) -> u16 {
    value
        .as_int()
        .and_then(|v| u16::try_from(v).ok())
        .or_else(|| value.as_uint().and_then(|v| u16::try_from(v).ok()))
        .unwrap_or(0)
}

fn parse_rows_property(value: &PropertyValue) -> Vec<RagdollRowData> {
    let Some(items) = value.as_items() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let fields = item.as_fields()?;
            let bone_index = fields.get(ROW_BONE_INDEX).map_or(0, parse_u16_property);
            let body = fields
                .get(ROW_BODY)
                .and_then(|field| match field {
                    PropertyValue::Node { value, .. } => Some(value.clone()),
                    other => other.as_string().map(str::to_owned),
                })
                .unwrap_or_default();
            let physics_weight = fields
                .get(ROW_PHYSICS_WEIGHT)
                .and_then(PropertyValue::as_float)
                .map_or(1.0, |weight| weight as f32);
            Some(RagdollRowData {
                bone_index,
                body,
                physics_weight,
            })
        })
        .collect()
}

fn option_records(options: &[(u16, String)]) -> Vec<UICollectionRecord> {
    options
        .iter()
        .enumerate()
        .map(|(index, (_, label))| {
            UICollectionRecord::new(
                UICollectionKey::Integer(index as i64),
                vec![UICollectionField::new("label", label.as_str())],
            )
        })
        .collect()
}

fn world_option_records(options: &[WorldNodeOption]) -> Vec<UICollectionRecord> {
    options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            UICollectionRecord::new(
                UICollectionKey::Integer(index as i64),
                vec![UICollectionField::new("label", option.label.as_str())],
            )
        })
        .collect()
}

fn parse_bone_index(raw: &str) -> Result<u16, String> {
    raw.trim()
        .parse::<u16>()
        .map_err(|_| "Bone index must be an integer from 0 to 65535.".to_owned())
}

fn parse_physics_weight(raw: &str) -> Result<f32, String> {
    let value = raw
        .trim()
        .parse::<f32>()
        .map_err(|_| "Physics weight must be a number between 0 and 1.".to_owned())?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err("Physics weight must be a number between 0 and 1.".to_owned());
    }
    Ok(value)
}

fn format_weight(weight: f32) -> String {
    if !weight.is_finite() {
        return "0".into();
    }
    let formatted = format!("{weight:.3}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".into()
    } else {
        trimmed.to_owned()
    }
}
