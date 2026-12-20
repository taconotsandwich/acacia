//! What a pointer that carries something means.
//!
//! A press that travels is not always a scroll. When it starts on an element
//! the author marked as a drag source, the travel means the element is being
//! carried somewhere, and what matters from then on is not where the pointer
//! is but what it is over: the drag holds on to the element it started from,
//! follows the compatible drop targets it crosses, and reports where it was
//! let go. This module holds that reading of a pointer's travel.
//!
//! The author states both halves. `acacia-drag` names what an element carries;
//! `acacia-drop` lists the kinds an element accepts. A drop target is compatible
//! when its list holds the source's kind, so an element accepts what it said
//! it accepts and nothing else, and a drag over an element that named nothing
//! is over no target at all.
//!
//! One canvas follows one drag at a time. The pointer driving it is the drag's
//! for as long as it is down -- gesture recognition gives it up, so the same
//! travel is never also a pan -- and the drag ends when that pointer lifts,
//! wherever it is, or is cancelled when the platform cancels its press.

use acacia_ui_api::{
    UIActionDrag, UIActionPayloadData, UIOptionElementId, UIPointerButton, UIPointerFacts, UIPointerId, UIValue,
};

use super::frame_builder::GestureHost;
use super::publish::pointer_facts;
use super::routing::RoutedFrame;
use super::*;
use acacia_ui_mount::mounted::interaction::DragState;

/// How far a pointer must travel before it carries rather than presses, in
/// logical window units. Shorter than the pan slop, so a drag source inside a
/// pannable element claims the pointer before a pan can start on it. A press
/// asking for a context menu that travels farther opens none.
pub(super) const DRAG_SLOP: f32 = 4.0;

/// The attribute that makes an element a drag source, naming what it carries.
const DRAG_ATTRIBUTE: &str = "acacia-drag";

/// The attribute that makes an element a drop target, listing the kinds it
/// accepts.
const DROP_ATTRIBUTE: &str = "acacia-drop";

/// One drag action: who it is addressed to, and the drag state it reports.
struct Report {
    /// Element the action is addressed to.
    addressee: u32,
    key: UIEventKey,
    /// Element the drag started from.
    source: u32,
    /// Compatible drop target under the pointer, when there is one.
    target: Option<u32>,
    facts: UIPointerFacts,
}

/// Advance this canvas's drag, publishing what it does.
///
/// Reports the pointer whose release a completed drag consumed. A pointer that
/// carried something did not click what it let go of, so routing publishes no
/// activation behind a completed drag.
pub(super) fn recognize(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureHost<'_>,
) -> Option<UIPointerId> {
    if state.drag == DragState::Resting {
        press(state, frame);
    }
    let started = start(state, stream.as_deref_mut(), frame, gestures);
    let DragState::Dragging { source, target, facts } = state.drag else {
        return None;
    };
    // A drag whose source is no longer there to hear about it, whose
    // pointer the window stopped reporting, or whose press the platform
    // cancelled, is over: it leaves what it was over and cancels where it was
    // last seen.
    let Some(pointer) = frame
        .pointer(facts.pointer)
        .filter(|pointer| pointer.cancel.is_none() && node_accepts_input(state, source))
    else {
        cancel(state, stream, frame, source, target, facts);
        return None;
    };
    let moved = pointer_facts(&pointer, UIPointerButton::None, pointer.delta);
    // The source hears the drag move before any target hears it arrive, as
    // the drag-and-drop processing model fires `drag` ahead of the target
    // update. The travel that recognized the drag is the slop, not movement
    // the source should follow, so the frame a drag opens on reports none.
    if !started && pointer.delta != [0.0, 0.0] {
        publish(
            stream.as_deref_mut(),
            frame,
            state,
            Report {
                addressee: source,
                key: UIEventId::Drag.at(UIEventPhase::Update),
                source,
                target,
                facts: moved,
            },
        );
    }
    let previous = target;
    let target = retarget(state, stream.as_deref_mut(), frame, &pointer, source, previous);
    state.drag = DragState::Dragging {
        source,
        target,
        facts: pointer_facts(&pointer, UIPointerButton::None, [0.0, 0.0]),
    };
    if !pointer.any_held {
        finish(state, stream, frame, &pointer, source, target);
        return Some(pointer.pointer);
    }
    // The target a held drag is over hears `dragover` as the drag arrives
    // and on every frame the pointer moves over it. A drag at rest reports
    // nothing, so it never keeps a frame loop that waits for input awake.
    if let Some(current) = target.filter(|_| target != previous || pointer.delta != [0.0, 0.0]) {
        publish(
            stream,
            frame,
            state,
            Report {
                addressee: current,
                key: UIEventId::DragOver.at(UIEventPhase::Update),
                source,
                target: Some(current),
                facts: moved,
            },
        );
    }
    None
}

/// Follow a pointer that pressed on a drag source. A canvas follows one drag,
/// so a press while one is already followed is not one.
fn press(state: &mut MountedUIInstance, frame: &RoutedFrame<'_>) {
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
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureHost<'_>,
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
    let travel = [pointer.position[0] - origin[0], pointer.position[1] - origin[1]];
    if travel[0].hypot(travel[1]) <= DRAG_SLOP {
        return false;
    }
    let facts = pointer_facts(&pointer, UIPointerButton::None, [0.0, 0.0]);
    state.drag = DragState::Dragging {
        source,
        target: None,
        facts,
    };
    // The pointer carries something now, so the gesture reading of the same
    // travel gives it up: it will not also tap or pan.
    gestures.with_recognizer(|rec| rec.release_to_drag(canvas_key(frame.canvas), facts.pointer.value()));
    publish(
        stream,
        frame,
        state,
        Report {
            addressee: source,
            key: UIEventId::Drag.at(UIEventPhase::Start),
            source,
            target: None,
            facts,
        },
    );
    true
}

/// Move the drag onto the compatible drop target under the pointer, reporting
/// each boundary it crosses. Answers the target it is over now.
///
/// The target the drag arrives at hears `dragenter` before the one it left
/// hears `dragleave`, as the drag-and-drop processing model orders them. A
/// target that stopped accepting input still hears the drag left it.
fn retarget(
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    pointer: &UIInputPointerFrame,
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
    let facts = pointer_facts(pointer, UIPointerButton::None, [0.0, 0.0]);
    let enter = next.map(|node| (node, UIEventId::DragOver.at(UIEventPhase::Start)));
    let leave = previous
        .filter(|&node| is_addressable(state, node))
        .map(|node| (node, UIEventId::DragOver.at(UIEventPhase::Cancel)));
    for (addressee, key) in enter.into_iter().chain(leave) {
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
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    pointer: &UIInputPointerFrame,
    source: u32,
    target: Option<u32>,
) {
    let facts = pointer_facts(pointer, pointer.up.unwrap_or(UIPointerButton::None), [0.0, 0.0]);
    if let Some(target) = target {
        publish(
            stream.as_deref_mut(),
            frame,
            state,
            Report {
                addressee: target,
                key: UIEventId::DragOver.at(UIEventPhase::End),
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
            key: UIEventId::Drag.at(UIEventPhase::End),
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
fn is_addressable(state: &MountedUIInstance, node: u32) -> bool {
    (node as usize) < state.node_count()
}

/// Give up the drag, telling whoever is still there to hear it. The target
/// learns the drag left it before the source learns the drag is off.
fn cancel(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    source: u32,
    target: Option<u32>,
    facts: UIPointerFacts,
) {
    for (addressee, key, named) in [
        (target, UIEventId::DragOver.at(UIEventPhase::Cancel), target),
        (Some(source), UIEventId::Drag.at(UIEventPhase::Cancel), target),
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
fn publish(stream: Option<&mut UIActionSink<'_>>, frame: &RoutedFrame<'_>, state: &MountedUIInstance, report: Report) {
    let Some(stream) = stream else {
        return;
    };
    let value = dragged_value(stream, state, report.source);
    let target = match report.target {
        Some(node) => UIOptionElementId::some(state.identify(node)),
        None => UIOptionElementId::none(),
    };
    push_ui_event(
        state,
        Some(stream),
        frame.canvas,
        UIActionSource::new(state, report.addressee),
        frame.window,
        report.key,
        frame.modifiers,
        UIActionPayloadData::Drag(UIActionDrag {
            source: state.identify(report.source),
            target,
            facts: report.facts,
            value,
        }),
    );
}

/// What the drag carries: the value its source holds, as text. A source
/// holding no value carries none rather than something invented for it.
fn dragged_value(stream: &mut UIActionSink<'_>, state: &MountedUIInstance, source: u32) -> UIValue {
    let Some(text) = state.value_at(source, "value") else {
        return UIValue::none();
    };
    match stream.push_text(text) {
        Some(text) => UIValue::text(text),
        None => UIValue::none(),
    }
}

/// The drag source a press on `node` starts: the nearest `acacia-drag` at or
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
            .is_some_and(|accepted| accepted.split_ascii_whitespace().any(|name| name == kind))
        {
            return Some(index);
        }
        current = view.parent(index);
    }
    None
}
