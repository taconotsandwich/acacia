//! The blink of the focused field's caret.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;

use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

const HALF_CYCLE: f64 = 0.5;
const EARLY: f64 = 0.001;

#[derive(Clone, Debug, Default)]
pub struct CaretBlink {
    watched: Option<Watched>,
    since: f64,
    hidden: Option<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Watched {
    node: Entity,
    window_focused: bool,
    anchor: usize,
    caret: usize,
    composing: bool,
}

impl CaretBlink {
    pub fn shown(&self, node: Entity) -> bool {
        self.hidden != Some(node)
    }
}

pub fn step(world: &mut World, state: &mut MountedUIInstance, window_focused: bool, now: f64) -> Option<f64> {
    let watched = {
        let views = UIWorldViews::new(world);
        let tree = views.tree(state);
        state
            .focused_node
            .filter(|&node| crate::systems::controls::is_text_input(tree, node))
            .map(|node| {
                let field = tree.field(node);
                let selection = field.map(acacia_text::TextFieldState::selection);
                Watched {
                    node,
                    window_focused,
                    anchor: selection.map_or(0, |selection| selection.anchor()),
                    caret: selection.map_or(0, |selection| selection.caret()),
                    composing: field.is_some_and(acacia_text::TextFieldState::is_composing),
                }
            })
    };
    let blink = &mut state.caret_blink;
    if watched != blink.watched {
        blink.watched = watched;
        blink.since = now;
    }
    let (hidden, wait) = match watched {
        None => (None, None),
        Some(watched) if !watched.window_focused => (Some(watched.node), None),
        Some(watched) if watched.composing || watched.anchor != watched.caret => (None, None),
        Some(watched) => {
            let elapsed = (now - blink.since).max(0.0);
            let phase = ((elapsed + EARLY) / HALF_CYCLE).floor();
            let off = phase % 2.0 == 1.0;
            (off.then_some(watched.node), Some((phase + 1.0) * HALF_CYCLE - elapsed))
        }
    };
    let was = std::mem::replace(&mut blink.hidden, hidden);
    if was != hidden {
        for node in [was, hidden].into_iter().flatten() {
            state.mark_dirty_slot(world, node, DirtyFlags::PAINT_DIRTY);
        }
    }
    wait
}
