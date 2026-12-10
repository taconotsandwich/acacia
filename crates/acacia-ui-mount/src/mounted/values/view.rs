use acacia_ui_api::{UiEventId, UiEventPhase, UiStateId};
use acacia_ui_paint::UiDynamicSourceId;
use std::str::FromStr;

use acacia_core::AssetId;
use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_style::{
    AUDIO_CUE_SLOTS, AUDIO_CUE_VOLUME_PROPERTY, AudioCue, AudioCueSlot, Declaration, MaterialSource,
};

use super::{super::MountedDom, MountedSelection, UiSelectionKey};
use crate::dom::DomTree;
use crate::mounted::MountedNode;

impl<'a> MountedDom<'a> {
    /// The path data authored on `<path>` (`d`) or synthesized at mount for
    /// `<circle>`, `<line>`, and `<rect>` inside `<svg>`.
    pub fn svg_path(self, idx: u32) -> Option<&'a str> {
        if self.dom.nodes[idx as usize].tag == "path" {
            self.value(idx, "d")
        } else {
            self.nodes[idx as usize].svg_path.as_deref()
        }
    }

    /// One value of a mounted element: what was written at runtime, or the
    /// authored attribute it started from.
    ///
    /// Control state (`checked`, `value`, `min`, `max`, `disabled`) is read
    /// through here, so a mounted control answers with what it holds now while
    /// the document keeps saying what it was authored with.
    pub fn value(self, idx: u32, name: &str) -> Option<&'a str> {
        self.nodes[idx as usize]
            .values
            .iter()
            .find(|(value_name, _)| value_name == name)
            .map(|(_, value)| value.as_str())
            .or_else(|| self.dom.nodes[idx as usize].attribute(name))
    }

    /// Every value this element answers with: the authored attributes it was
    /// given, with whatever was written at runtime in their place.
    ///
    /// Reading them one by one is what the runtime does; this is for a consumer
    /// that mirrors the whole element, such as the editor's Game View.
    pub fn attributes(self, idx: u32) -> Vec<(String, String)> {
        let mut attributes = self.dom.nodes[idx as usize].attributes.clone();
        for (name, value) in &self.nodes[idx as usize].values {
            match attributes.iter_mut().find(|(slot, _)| slot == name) {
                Some(slot) => slot.1.clone_from(value),
                None => attributes.push((name.clone(), value.clone())),
            }
        }
        attributes
    }

    /// Whether this control is checked (`checked` attribute or selected `<option>`).
    ///
    /// A `checked` value counts as checked unless it is exactly `"false"` or
    /// `"mixed"`, so authored `checked`, `checked="true"`, and
    /// `checked="checked"` are all on while the native toggle path writes an
    /// explicit `"true"`/`"false"`. An `<option>` inside a `<select>` matches
    /// `:checked` when selected.
    pub fn is_checked(self, idx: u32) -> bool {
        if crate::systems::controls::select::option_owner(self, idx).is_some() {
            return self.is_selected(idx);
        }
        matches!(self.value(idx, "checked"), Some(value) if value != "false" && value != "mixed")
    }

    /// Whether this control can say neither one thing nor the other.
    ///
    /// `checked="mixed"` is the third answer a checkbox can give: a box
    /// standing for several others, some of which are on. It is spelled in the
    /// same value the other two are so that a control has one state and not
    /// two that could disagree, which is why `is_checked` refuses it. A control
    /// holding a number rather than a state says the same thing by being
    /// written `indeterminate`: a progress bar reporting work that cannot say
    /// how far along it is.
    pub fn is_indeterminate(self, idx: u32) -> bool {
        matches!(self.value(idx, "checked"), Some("mixed"))
            || matches!(self.value(idx, "indeterminate"), Some(value) if value != "false")
    }

    /// Whether this element is one of the records its parent has selected.
    ///
    /// What is selected is held by the element that selects, in whichever of
    /// the two spellings was written, so this reads the parent's selection and
    /// asks whether it names this child: a position among the parent's element
    /// children, or a key, which for an authored child is its `value`. An
    /// element whose parent selects nothing is not selected, and neither is a
    /// root, which has no parent to be selected by.
    pub fn is_selected(self, idx: u32) -> bool {
        if let Some(owner) = crate::systems::controls::select::option_owner(self, idx) {
            return self
                .selection(owner)
                .keys
                .contains(&crate::systems::controls::select::key(self, idx));
        }
        let Some(parent) = self.dom.nodes[idx as usize].parent else {
            return false;
        };
        if let Some(selected) = crate::systems::controls::panels::is_selected(self, idx) {
            return selected;
        }
        let selection = self.selection(parent);
        if let Some(key) = &self.nodes[idx as usize].item_key {
            if !selection.keys.is_empty() {
                return selection.keys.contains(key);
            }
            return selection.keys.contains(key)
                || selection
                    .index
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|position| {
                        self.dom
                            .element_children(parent)
                            .filter(|&child| self.nodes[child as usize].item_key.is_some())
                            .nth(position)
                    })
                    == Some(idx);
        }
        let by_index = selection.index.and_then(|index| {
            let position = usize::try_from(index).ok()?;
            self.dom.element_children(parent).nth(position)
        });
        if by_index == Some(idx) {
            return true;
        }
        let Some(value) = self.value(idx, "value") else {
            return false;
        };
        selection.keys.iter().any(|key| match key {
            UiSelectionKey::Text(text) => text == value,
            UiSelectionKey::Integer(number) => value.parse::<i64>().is_ok_and(|parsed| parsed == *number),
        })
    }

    /// Whether this control is disabled and must not respond to input.
    pub fn is_disabled(self, idx: u32) -> bool {
        matches!(self.value(idx, "disabled"), Some(value) if value != "false")
    }

    /// The run stored at this index: an authored text node, or the writable
    /// slot of an element authored empty. Neither form changes DOM topology.
    pub fn text(self, idx: u32) -> Option<&'a str> {
        let node = &self.dom.nodes[idx as usize];
        self.nodes[idx as usize].text.as_deref().or_else(|| node.text())
    }

    /// The element's own text, across its direct text runs.
    ///
    /// An element whose writable text slot holds no authored run keeps its
    /// runtime text on the element itself, which is what this answers with.
    pub fn direct_text_content(self, idx: u32) -> Option<String> {
        if !self.dom.nodes[idx as usize].is_text() {
            if let Some(text) = self.nodes[idx as usize].text.as_deref() {
                return Some(text.to_owned());
            }
            if self.node(idx).tag == "input" && crate::systems::controls::is_text_input(self, idx) {
                return self.value(idx, "value").map(str::to_owned);
            }
        }
        let mut content = String::new();
        let mut found = false;
        for child in self.dom.direct_text_nodes(idx) {
            if let Some(text) = self.text(child) {
                content.push_str(text);
                found = true;
            }
        }
        found.then_some(content)
    }

    /// The classes this element matches with: the runtime list once a class was
    /// toggled, the authored one until then.
    pub fn classes(self, idx: u32) -> &'a [String] {
        match self.nodes[idx as usize].classes.as_deref() {
            Some(classes) => classes,
            None => &self.dom.nodes[idx as usize].classes,
        }
    }

    /// The custom presentation states set on this element, in ascending
    /// identifier order.
    ///
    /// They are the identifiers the one interned store handed out, which is
    /// what `:state()` matches against: nothing here keeps the names.
    pub fn custom_states(self, idx: u32) -> &'a [UiStateId] {
        &self.nodes[idx as usize].custom_states
    }

    /// Whether one custom presentation state is set on this element.
    pub fn has_custom_state(self, idx: u32, state: UiStateId) -> bool {
        self.nodes[idx as usize].custom_states.binary_search(&state).is_ok()
    }

    /// The style overrides written onto this element at runtime.
    pub fn presentation(self, idx: u32) -> &'a [Declaration] {
        &self.nodes[idx as usize].presentation
    }

    /// The dynamic image source attached to this element, when a package
    /// attached one.
    pub fn dynamic_image(self, idx: u32) -> Option<UiDynamicSourceId> {
        match self.image_source(idx) {
            Some(acacia_ui_paint::UiImageSource::Dynamic(id)) => Some(*id),
            _ => None,
        }
    }

    /// The package-owned image replacing this element's authored content.
    pub fn image_source(self, idx: u32) -> Option<&'a acacia_ui_paint::UiImageSource> {
        self.nodes[idx as usize].image_source.as_ref()
    }

    pub fn image_placement(self, idx: u32) -> Option<acacia_ui_paint::UiImagePlacement> {
        self.nodes[idx as usize].image_placement
    }

    /// What the element at `idx` has selected. An element that selects nothing
    /// holds an empty selection.
    pub fn selection(self, idx: u32) -> &'a MountedSelection {
        &self.nodes[idx as usize].selection
    }

    /// Whether the runtime shows the node at `idx`. This is the runtime gate
    /// alone: a node the author hid is not shown whatever this answers.
    pub fn is_visible(self, idx: u32) -> bool {
        self.nodes[idx as usize].visible
    }

    /// Effective custom material referenced by element `idx`, resolving CSS `material`
    /// first and falling back to the authored/runtime `material` attribute.
    pub fn material_source(self, idx: u32) -> MaterialSource {
        let computed = &self.nodes[idx as usize].computed_style.material;
        if *computed != MaterialSource::None {
            return computed.clone();
        }
        let Some(raw) = self.value(idx, "material").map(str::trim) else {
            return MaterialSource::None;
        };
        if raw.is_empty() || raw.eq_ignore_ascii_case("none") || raw.starts_with('$') {
            return MaterialSource::None;
        }
        let raw_id = raw
            .split_once(':')
            .and_then(|(scheme, rest)| scheme.eq_ignore_ascii_case("asset").then_some(rest))
            .unwrap_or(raw);
        if let Ok(id) = AssetId::from_str(raw_id) {
            MaterialSource::Asset(id)
        } else {
            MaterialSource::Url(raw.to_owned())
        }
    }

    /// Effective declarative audio cue `(source, volume)` for `(event, phase)` on
    /// element `idx`, resolving CSS `audio-cue-*` first and falling back to
    /// element attributes (`audio-cue-<slot>` then shorthand).
    pub fn audio_cue(self, idx: u32, event: UiEventId, phase: UiEventPhase) -> Option<(AudioCueSource, f32)> {
        node_audio_cue(self.dom, &self.nodes[idx as usize], idx, event, phase)
    }

    /// Whether element `idx` defines any non-none audio cue for `event` across any phase.
    pub fn has_audio_cue_for_event(self, idx: u32, event: UiEventId) -> bool {
        node_has_audio_cue_for_event(self.dom, &self.nodes[idx as usize], idx, event)
    }
}

fn node_value<'a>(dom: &'a DomTree, node: &'a MountedNode, idx: u32, name: &str) -> Option<&'a str> {
    node.values
        .iter()
        .find(|(value_name, _)| value_name == name)
        .map(|(_, value)| value.as_str())
        .or_else(|| dom.nodes[idx as usize].attribute(name))
}

fn node_audio_cue_volume(dom: &DomTree, node: &MountedNode, idx: u32) -> f32 {
    if let Some((_, raw)) = node.values.iter().find(|(k, _)| k == AUDIO_CUE_VOLUME_PROPERTY)
        && let Ok(vol) = raw.trim().parse::<f32>()
        && vol.is_finite()
        && vol >= 0.0
    {
        return vol;
    }
    let css_vol = node.computed_style.audio_cues.volume;
    if (css_vol - 1.0).abs() > f32::EPSILON {
        return if css_vol.is_finite() && css_vol >= 0.0 {
            css_vol
        } else {
            1.0
        };
    }
    if let Some(raw) = dom.nodes[idx as usize].attribute(AUDIO_CUE_VOLUME_PROPERTY)
        && let Ok(vol) = raw.trim().parse::<f32>()
        && vol.is_finite()
        && vol >= 0.0
    {
        return vol;
    }
    1.0
}

pub(crate) fn node_audio_cue(
    dom: &DomTree,
    node: &MountedNode,
    idx: u32,
    event: UiEventId,
    phase: UiEventPhase,
) -> Option<(AudioCueSource, f32)> {
    let slot = AudioCueSlot::from_event(event, phase)?;
    let mult = node_audio_cue_volume(dom, node, idx);
    let scale = |cue_vol: f32| {
        if cue_vol.is_finite() && mult.is_finite() {
            (cue_vol * mult).max(0.0)
        } else {
            cue_vol
        }
    };
    if let Some(cue) = node.computed_style.audio_cues.get(event, phase) {
        return Some((cue.source.clone(), scale(cue.volume)));
    }
    let raw = node_value(dom, node, idx, slot.css_name())
        .or_else(|| slot.shorthand_name().and_then(|name| node_value(dom, node, idx, name)))?;
    let cue = AudioCue::parse_attribute(raw)?;
    if cue.is_none() {
        return None;
    }
    Some((cue.source, scale(cue.volume)))
}

pub(crate) fn node_has_audio_cue_for_event(dom: &DomTree, node: &MountedNode, idx: u32, event: UiEventId) -> bool {
    if node.computed_style.audio_cues.has_event(event) {
        return true;
    }
    AUDIO_CUE_SLOTS.iter().filter(|meta| meta.event == event).any(|meta| {
        let raw = node_value(dom, node, idx, meta.css_name)
            .or_else(|| meta.shorthand.and_then(|s| node_value(dom, node, idx, s)));
        raw.and_then(AudioCue::parse_attribute)
            .is_some_and(|cue| !cue.is_none())
    })
}
