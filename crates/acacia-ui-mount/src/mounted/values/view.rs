use acacia_ui_api::{UiEventId, UiEventPhase, UiStateId};
use acacia_ui_paint::UiDynamicSourceId;

use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_style::{Declaration, MaterialSource};

use super::{super::MountedDom, MountedSelection, UiSelectionKey};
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
        if let Some(value) = self.nodes[idx as usize]
            .values
            .iter()
            .find(|(value_name, _)| value_name == name)
            .map(|(_, value)| value.as_str())
        {
            return Some(value);
        }
        if name.eq_ignore_ascii_case("style") {
            return self.style_attribute(idx);
        }
        self.dom.nodes[idx as usize].attribute(name)
    }

    fn style_attribute(self, idx: u32) -> Option<&'a str> {
        self.nodes[idx as usize]
            .style_attribute
            .get_or_init(|| {
                let decls = self.nodes[idx as usize]
                    .inline_style
                    .as_deref()
                    .unwrap_or(&self.dom.nodes[idx as usize].inline_style);
                if decls.is_empty() {
                    return self.dom.nodes[idx as usize].attribute("style").map(str::to_owned);
                }
                Some(format_inline_style(decls))
            })
            .as_deref()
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

    /// Custom material of element `idx`: its computed `-acacia-material`.
    pub fn material_source(self, idx: u32) -> MaterialSource {
        self.nodes[idx as usize].computed_style.material.clone()
    }

    /// Effective declarative audio cue `(source, volume)` for `(event, phase)` on
    /// element `idx`, resolved from CSS `-acacia-audio-cue-*`.
    pub fn audio_cue(self, idx: u32, event: UiEventId, phase: UiEventPhase) -> Option<(AudioCueSource, f32)> {
        node_audio_cue(&self.nodes[idx as usize], event, phase)
    }

    /// Whether element `idx` defines any non-none audio cue for `event` across any phase.
    pub fn has_audio_cue_for_event(self, idx: u32, event: UiEventId) -> bool {
        self.nodes[idx as usize].computed_style.audio_cues.has_event(event)
    }
}

pub(crate) fn format_inline_style(decls: &[Declaration]) -> String {
    let mut out = String::new();
    let mut last_authored: Option<(acacia_ui_style::SpecifiedOrigin, &str)> = None;
    for decl in decls {
        if decl.value.custom_property().is_some() {
            if !out.is_empty() {
                out.push_str("; ");
            }
            decl.write_custom_property(&mut out);
            last_authored = None;
            continue;
        }
        let key = (decl.value.origin(), decl.value.written_as());
        if last_authored == Some(key) {
            continue;
        }
        last_authored = Some(key);
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(decl.value.written_as());
        out.push_str(": ");
        out.push_str(decl.value.css());
        if decl.important {
            out.push_str(" !important");
        }
    }
    out
}

pub(crate) fn node_audio_cue(
    node: &MountedNode,
    event: UiEventId,
    phase: UiEventPhase,
) -> Option<(AudioCueSource, f32)> {
    node.computed_style
        .audio_cues
        .effective_cue(event, phase)
        .map(|(source, volume)| (source.clone(), volume))
}
