//! What a pointer that carries something means.
//!
//! A press that travels is not always a scroll. When it starts on an element
//! the author marked as a drag source, the travel means the element is being
//! carried somewhere, and what matters from then on is not where the pointer
//! is but what it is over: the drag holds on to the element it started from,
//! follows the compatible drop targets it crosses, and reports where it was
//! let go. This module holds that reading of a pointer's travel.
//!
//! The author states both halves. `data-drag` names what an element carries;
//! `data-drop` lists the kinds an element accepts. A drop target is compatible
//! when its list holds the source's kind, so an element accepts what it said
//! it accepts and nothing else, and a drag over an element that named nothing
//! is over no target at all.
//!
//! One canvas follows one drag at a time. The pointer driving it is the drag's
//! for as long as it is down -- gesture recognition gives it up, so the same
//! travel is never also a pan -- and the drag ends when that pointer lifts,
//! wherever it is.

use acacia_ui_api::{
    UiActionDrag, UiActionPayloadData, UiOptionElementId, UiPointerButton, UiPointerFacts,
    UiPointerId, UiValue,
};

use super::frame::{PointerFrame, RoutedFrame};
use super::publish::pointer_facts;
use super::*;

/// How far a pointer must travel before it carries rather than presses, in
/// logical window units. Shorter than the pan slop, so a drag source inside a
/// pannable element claims the pointer before a pan can start on it.
const DRAG_SLOP: f32 = 4.0;

/// The attribute that makes an element a drag source, naming what it carries.
const DRAG_ATTRIBUTE: &str = "data-drag";

/// The attribute that makes an element a drop target, listing the kinds it
/// accepts.
const DROP_ATTRIBUTE: &str = "data-drop";

/// What one canvas's drag is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum DragState {
    /// Nothing is being carried.
    #[default]
    Resting,
    /// A pointer is down on a drag source and has not yet travelled far enough
    /// to be carrying it.
    Pressed {
        pointer: UiPointerId,
        /// Element the press landed on, or the nearest drag source above it.
        source: u32,
        /// Where the press landed, in logical window units.
        origin: [f32; 2],
    },
    /// A drag is in flight.
    Dragging {
        /// Element the drag started from.
        source: u32,
        /// The compatible drop target under the pointer, when it is over one.
        target: Option<u32>,
        /// Where the pointer was last seen, holding no movement of its own, so
        /// a drag the window stops reporting still cancels where it left off.
        facts: UiPointerFacts,
    },
}

/// One drag action: who it is addressed to, and the drag state it reports.
struct Report {
    /// Element the action is addressed to.
    addressee: u32,
    key: UiEventKey,
    /// Element the drag started from.
    source: u32,
    /// Compatible drop target under the pointer, when there is one.
    target: Option<u32>,
    facts: UiPointerFacts,
}

/// Advance this canvas's drag, publishing what it does.
///
/// Reports the pointer whose release a completed drag consumed. A pointer that
/// carried something did not click what it let go of, so routing publishes no
/// activation behind a completed drag.
pub(super) fn recognize(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
) -> Option<UiPointerId> {
    if state.drag == DragState::Resting {
        press(state, frame);
    }
    let started = start(state, stream.as_deref_mut(), frame);
    let DragState::Dragging {
        source,
        target,
        facts,
    } = state.drag
    else {
        return None;
    };
    // A drag whose source is no longer there to hear about it, or whose
    // pointer the window stopped reporting, is over: it leaves what it was
    // over and cancels where it was last seen.
    let (Some(pointer), true) = (
        frame.pointer(facts.pointer),
        node_accepts_input(state, source),
    ) else {
        cancel(state, stream, frame, source, target, facts);
        return None;
    };
    let resting = pointer_facts(&pointer, UiPointerButton::None, [0.0, 0.0]);
    let target = retarget(
        state,
        stream.as_deref_mut(),
        frame,
        &pointer,
        source,
        target,
    );
    state.drag = DragState::Dragging {
        source,
        target,
        facts: resting,
    };
    if !pointer.any_held {
        finish(state, stream, frame, &pointer, source, target);
        return Some(pointer.pointer);
    }
    // The travel that recognized the drag is the slop, not movement the source
    // should follow, so the frame a drag opens on reports no movement.
    if !started && pointer.delta != [0.0, 0.0] {
        publish(
            stream,
            frame,
            state,
            Report {
                addressee: source,
                key: UiEventId::Drag.at(UiEventPhase::Update),
                source,
                target,
                facts: pointer_facts(&pointer, UiPointerButton::None, pointer.delta),
            },
        );
    }
    None
}

/// Follow a pointer that pressed on a drag source. A canvas follows one drag,
/// so a press while one is already followed is not one.
fn press(state: &mut MountedUiInstance, frame: &RoutedFrame<'_>) {
    for pointer in frame.pointers {
        if pointer.down.is_none() {
            continue;
        }
        let Some(source) = frame
            .target(pointer.pointer)
            .filter(|&node| node_accepts_input(state, node))
            .and_then(|node| drag_source(state.view(), node))
        else {
            continue;
        };
        state.drag = DragState::Pressed {
            pointer: pointer.pointer,
            source,
            origin: pointer.position,
        };
        return;
    }
}

/// Recognize the drag once the press has travelled past the slop, reporting
/// whether it opened this frame. A press that lifts first, or whose source
/// stops accepting input, was never a drag and is forgotten silently.
fn start(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
) -> bool {
    let DragState::Pressed {
        pointer,
        source,
        origin,
    } = state.drag
    else {
        return false;
    };
    let held = frame.pointer(pointer).filter(|frame| frame.any_held);
    let (Some(pointer), true) = (held, node_accepts_input(state, source)) else {
        state.drag = DragState::Resting;
        return false;
    };
    let travel = [
        pointer.position[0] - origin[0],
        pointer.position[1] - origin[1],
    ];
    if travel[0].hypot(travel[1]) <= DRAG_SLOP {
        return false;
    }
    let facts = pointer_facts(&pointer, UiPointerButton::None, [0.0, 0.0]);
    state.drag = DragState::Dragging {
        source,
        target: None,
        facts,
    };
    // The pointer carries something now, so the gesture reading of the same
    // travel gives it up: it will not also tap or pan.
    gesture::release_to_drag(state, facts.pointer);
    publish(
        stream,
        frame,
        state,
        Report {
            addressee: source,
            key: UiEventId::Drag.at(UiEventPhase::Start),
            source,
            target: None,
            facts,
        },
    );
    true
}

/// Move the drag onto the compatible drop target under the pointer, reporting
/// each boundary it crosses. Answers the target it is over now.
fn retarget(
    state: &MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    pointer: &PointerFrame,
    source: u32,
    previous: Option<u32>,
) -> Option<u32> {
    let next = frame
        .target(pointer.pointer)
        .and_then(|node| drop_target(state.view(), node, source))
        .filter(|&node| node_accepts_input(state, node));
    if next == previous {
        return previous;
    }
    let facts = pointer_facts(pointer, UiPointerButton::None, [0.0, 0.0]);
    for (addressee, key) in [
        (previous, UiEventId::DragOver.at(UiEventPhase::Cancel)),
        (next, UiEventId::DragOver.at(UiEventPhase::Start)),
    ] {
        let Some(addressee) = addressee.filter(|&node| node_accepts_input(state, node)) else {
            continue;
        };
        publish(
            stream.as_deref_mut(),
            frame,
            state,
            Report {
                addressee,
                key,
                source,
                target: Some(addressee),
                facts,
            },
        );
    }
    next
}

/// Complete the drag: drop it on the target it was let go over, then close it
/// at the source. A drag let go over nothing drops on nothing and still closes,
/// so the source always learns the drag is over.
fn finish(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    pointer: &PointerFrame,
    source: u32,
    target: Option<u32>,
) {
    let facts = pointer_facts(
        pointer,
        pointer.up.unwrap_or(UiPointerButton::None),
        [0.0, 0.0],
    );
    if let Some(target) = target {
        publish(
            stream.as_deref_mut(),
            frame,
            state,
            Report {
                addressee: target,
                key: UiEventId::DragOver.at(UiEventPhase::End),
                source,
                target: Some(target),
                facts,
            },
        );
    }
    publish(
        stream,
        frame,
        state,
        Report {
            addressee: source,
            key: UiEventId::Drag.at(UiEventPhase::End),
            source,
            target,
            facts,
        },
    );
    state.drag = DragState::Resting;
}

/// Whether an action may still name `node`: it is an element of the tree the
/// drag is running on.
///
/// A drag that is giving up reports to whoever is still there to hear it, an
/// element that stopped accepting input included -- that is usually why it is
/// giving up, and the source that started a drag always learns it is over.
fn is_addressable(state: &MountedUiInstance, node: u32) -> bool {
    (node as usize) < state.node_count()
}

/// Give up the drag, telling whoever is still there to hear it. The target
/// learns the drag left it before the source learns the drag is off.
fn cancel(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    source: u32,
    target: Option<u32>,
    facts: UiPointerFacts,
) {
    for (addressee, key, named) in [
        (target, UiEventId::DragOver.at(UiEventPhase::Cancel), target),
        (
            Some(source),
            UiEventId::Drag.at(UiEventPhase::Cancel),
            target,
        ),
    ] {
        let Some(addressee) = addressee.filter(|&node| is_addressable(state, node)) else {
            continue;
        };
        publish(
            stream.as_deref_mut(),
            frame,
            state,
            Report {
                addressee,
                key,
                source,
                target: named,
                facts,
            },
        );
    }
    state.drag = DragState::Resting;
}

/// Publish one drag action, carrying the value its source holds.
fn publish(
    stream: Option<&mut UiActionStream>,
    frame: &RoutedFrame<'_>,
    state: &MountedUiInstance,
    report: Report,
) {
    let Some(stream) = stream else {
        return;
    };
    let value = dragged_value(stream, state, report.source);
    let target = match report.target {
        Some(node) => UiOptionElementId::some(state.identify(node)),
        None => UiOptionElementId::none(),
    };
    push_ui_event(
        Some(stream),
        frame.canvas,
        UiActionSource::new(state, report.addressee),
        frame.window,
        report.key,
        frame.modifiers,
        UiActionPayloadData::Drag(UiActionDrag {
            source: state.identify(report.source),
            target,
            facts: report.facts,
            value,
        }),
    );
}

/// What the drag carries: the value its source holds, as text. A source
/// holding no value carries none rather than something invented for it.
fn dragged_value(stream: &mut UiActionStream, state: &MountedUiInstance, source: u32) -> UiValue {
    let Some(text) = state.value_at(source, "value") else {
        return UiValue::none();
    };
    match stream.push_text(text) {
        Some(text) => UiValue::text(text),
        None => UiValue::none(),
    }
}

/// The drag source a press on `node` starts: the nearest `data-drag` at or
/// above it, so a press anywhere inside a draggable element carries it.
fn drag_source(view: MountedDom<'_>, node: u32) -> Option<u32> {
    let mut current = Some(node);
    while let Some(index) = current {
        if view.value(index, DRAG_ATTRIBUTE).is_some() {
            return Some(index);
        }
        current = view.parent(index);
    }
    None
}

/// The drop target under `node` for a drag out of `source`: the nearest
/// ancestor whose accepted kinds hold the kind the source carries.
fn drop_target(view: MountedDom<'_>, node: u32, source: u32) -> Option<u32> {
    let kind = view.value(source, DRAG_ATTRIBUTE)?;
    let mut current = Some(node);
    while let Some(index) = current {
        if view
            .value(index, DROP_ATTRIBUTE)
            .is_some_and(|accepted| accepted.split_whitespace().any(|name| name == kind))
        {
            return Some(index);
        }
        current = view.parent(index);
    }
    None
}
