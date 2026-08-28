//! Whether an authored `<video>` element can put a picture in front of anyone.
//!
//! # Visibility and offscreen policy
//!
//! A surface nobody can see keeps its clock and its soundtrack and stops asking
//! for pictures. Both halves are deliberate.
//!
//! Stopping the pictures is where the cost is. A hidden 1080p surface was
//! decoding thirty frames a second across
//! [`DecodeBudget::threads_per_decoder`](crate::decode::DecodeBudget::threads_per_decoder)
//! threads and holding three plane textures, for nobody. A surface hidden
//! before it ever plays goes further and never opens a decoder at all, so it
//! also stops taking one of
//! [`DecodeBudget::MAX_DECODERS`](crate::decode::DecodeBudget::MAX_DECODERS)
//! slots from the surfaces that are on screen.
//!
//! Keeping the clock is what makes this a presentation policy rather than a
//! transport one. A hidden clip's position advances, its audio plays, and an
//! unlooped one still reaches its end and stops. That is what `<video>` does in
//! a browser under `display: none`, and it is the only reading that leaves
//! `pause()` meaning something: hiding an element is not a transport command,
//! and a game that wanted the transport moved has one to call.
//!
//! Resuming asks for the picture with a **seek** rather than a poll, which is
//! [`PlaybackSession::set_picture_wanted`](crate::session::PlaybackSession::set_picture_wanted)'s
//! whole reason for existing. A poll decodes forward through every frame
//! between the picture held and the clock -- one frame in ordinary playback,
//! and ten minutes of them after ten minutes hidden. A seek lands on the
//! enclosing keyframe and costs a GOP however long the surface was away.
//!
//! # What counts as hidden
//!
//! Exactly what the painter refuses to draw, read the way the painter reads it.
//! The two disagreeing is how a video that is on screen freezes:
//!
//! * `display: none` on the element or on any ancestor. It does not inherit as
//!   a style, so the ancestors have to be walked; the painter returns before
//!   recursing, which is what hides the subtree.
//! * `visibility: hidden`. This one does inherit, so the element's own computed
//!   value already carries an ancestor's and no walk is needed.
//! * `opacity` at zero, **on the element only**. Opacity does not compose down
//!   the tree in this engine -- each node's geometry is emitted at its own
//!   value, so an ancestor at zero leaves its children opaque. Reading it as
//!   CSS does would hide a video that is being drawn.
//! * An empty box, or one that no `overflow: hidden` ancestor's clip rectangle
//!   overlaps. The root's box is the outermost such rectangle whether or not it
//!   says so, because what lies outside the canvas is not presented.
//!   `overflow: scroll` is **not** treated as a clip, because the painter does
//!   not treat it as one either.
//! * The window the canvas targets being minimized.
//!
//! # What is not modelled, and why
//!
//! **Occlusion.** Deciding that another element covers this one needs a pass
//! over the whole draw list every frame, which costs more than the decode it
//! would save on the documents where it would fire at all. A wrong answer also
//! fails in the expensive direction: it blanks a video somebody is watching.
//!
//! **An inactive editor tab.** The editor host runs this plugin inside a
//! viewport world of its own. Whether that world ticks is the host's decision,
//! and a world that does not tick asks for no frames already -- so there is
//! nothing here to add that is not the host restating itself.
//!
//! **An unfocused window.** Not hidden. It is still on screen, and a game
//! playing a cutscene behind a chat overlay is still playing it.
//!
//! **A hidden canvas.** There is no canvas-level visible flag in this engine.
//! What a canvas can be hidden by is its window, and that is read. The near
//! miss is a canvas targeting a window [`Windows`] does not name, which is
//! deliberately read as visible: layout skips such a canvas, but paint still
//! emits a draw entry for it, so whether it reaches a screen is the renderer's
//! answer rather than one this crate can read off the document.
//!
//! **App suspension.** There is no suspend or resume signal in this engine to
//! read. On desktop the window's own `minimized` is the fact that exists, and
//! it is read; a mobile or web lifecycle event would belong here and does not
//! exist yet, because neither target ships.
//!
//! Every unknown resolves to visible: no `Windows` resource, a window the
//! resource does not name, a node with no layout box of its own. The asymmetry
//! is the point. Being wrong about visible costs decode work that was going to
//! be spent anyway; being wrong about hidden freezes a picture somebody is
//! looking at.

use acacia_ui::UICanvasState;
use acacia_ui_style::{Display, Overflow, Visibility};
use acacia_window::Windows;

/// Whether the element at `index` can put a picture on screen this frame.
pub(super) fn element_is_visible(
    canvas: &UICanvasState,
    index: u32,
    windows: Option<&Windows>,
) -> bool {
    let minimized = windows.is_some_and(|windows| {
        windows
            .get(canvas.target_window)
            .is_some_and(|window| window.minimized)
    });
    !minimized && element_is_drawn(canvas, index)
}

/// The document's own answer: is this element painted at all, and does what it
/// is painted into overlap it.
fn element_is_drawn(canvas: &UICanvasState, index: u32) -> bool {
    let Some(node) = canvas.dom.nodes.get(index as usize) else {
        return false;
    };
    let style = &node.computed_style;
    if style.visibility == Visibility::Hidden || style.opacity <= 0.0 {
        return false;
    }

    // Boxes are an answer only once the document has been laid out, and a
    // canvas whose root has no area has not been. Layout runs earlier in the
    // frame than this does, so in a running world it always has -- but a
    // document mounted this frame has not, and neither has one in a test that
    // never asked for it. Reading unlaid boxes would report every surface in
    // the document hidden, so an unlaid document is judged on its styles alone.
    let laid_out = layout_of(canvas, canvas.dom.root)
        .is_some_and(|root| root.width > 0.0 && root.height > 0.0);
    let size = match layout_of(canvas, index) {
        Some(layout) if laid_out => {
            if layout.width <= 0.0 || layout.height <= 0.0 {
                return false;
            }
            [layout.width, layout.height]
        }
        _ => [0.0, 0.0],
    };

    // `offset` is where the element's box sits relative to the box origin of
    // the node being examined. The painter places a child at
    // `parent_absolute + child_layout`, so stepping up one level adds the
    // layout of the level stepped off -- which is why the accumulation happens
    // after the test rather than before it, and why no absolute coordinate is
    // ever needed.
    let mut offset = [0.0f32, 0.0f32];
    let mut current = index;
    loop {
        let Some(node) = canvas.dom.nodes.get(current as usize) else {
            return true;
        };
        if node.computed_style.display == Display::None {
            return false;
        }
        let layout = match layout_of(canvas, current) {
            Some(layout) if laid_out => layout,
            _ => return true,
        };
        let clips = node.computed_style.overflow == Overflow::Hidden || node.parent.is_none();
        if clips && !overlaps(offset, size, [layout.width, layout.height]) {
            return false;
        }
        let Some(parent) = node.parent else {
            return true;
        };
        offset[0] += layout.x;
        offset[1] += layout.y;
        current = parent;
    }
}

fn layout_of(canvas: &UICanvasState, index: u32) -> Option<acacia_ui_layout::LayoutResult> {
    let taffy = canvas.dom.nodes.get(index as usize)?.taffy_node?;
    Some(canvas.layout_tree.layout(taffy))
}

/// Does a box at `offset` sized `size` overlap the rectangle at this node's own
/// origin sized `clip`? Touching edges do not: a zero-width sliver shows no
/// picture.
fn overlaps(offset: [f32; 2], size: [f32; 2], clip: [f32; 2]) -> bool {
    offset[0] < clip[0]
        && offset[1] < clip[1]
        && offset[0] + size[0] > 0.0
        && offset[1] + size[1] > 0.0
}
