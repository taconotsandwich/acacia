use acacia_core::Entity;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::{input_focus::InputContext, session_thread::SessionHandle};
use acacia_script_rs::script::ScriptCtx;
use acacia_ui_api::{UIEvent, UIListenerOptions};
use acacia_ui_mount::dom::Document;

use crate::EditorShell;

mod cursor;
mod declared;
pub(crate) mod game_view;
mod keyboard;
pub(crate) mod overlays;
mod pointer;
mod text_input;
pub(crate) mod toolbar;

pub(crate) fn listen_for_game_keys(ctx: &ScriptCtx<'_>, doc: &Document<'_>, element: Entity) {
    let Some(el) = doc.get_element(element) else {
        return;
    };
    let listener = ctx.ui_listener(prevent_game_key_default);
    let _ = el.add_event_listener(
        "keydown",
        UIListenerOptions::default()
            .with_capture(false)
            .with_passive(false)
            .with_once(false),
        listener,
    );
}

fn prevent_game_key_default(_: &mut EditorShell, event: &mut UIEvent, ctx: &mut ScriptCtx<'_>) {
    // Keep editor navigation from taking focus before the Game View routes
    // the physical key to the game.
    if ctx.resource::<SessionHandle>().is_some_and(|session| {
        crate::play_games::focused(&session.read().snapshot).is_some_and(|game| game.has_window())
    }) {
        event.prevent_default();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    World,
    Game,
}

impl View {
    fn named(name: &str) -> Option<Self> {
        match name {
            "world-input" => Some(Self::World),
            "game-input" => Some(Self::Game),
            _ => None,
        }
    }

    fn input(self) -> &'static str {
        match self {
            Self::World => "world-input",
            Self::Game => "game-input",
        }
    }
}

#[derive(Clone)]
struct Focus {
    view: View,
    element: Entity,
    window: u64,
    owner: DockWindow,
    claim: String,
}

#[derive(Clone, Default)]
pub(crate) struct Viewport {
    focus: Option<Focus>,
    hovered: Option<(View, u64, Entity)>,
    cursor: cursor::GameCursor,
    world_keys: std::collections::BTreeSet<String>,
    /// The index of the game the window's text input is claimed for.
    composes_for: Option<usize>,
    pub game: game_view::GameView,
    pub tools: declared::DeclaredTools,
}

impl Viewport {
    pub fn release(&mut self, session: &SessionHandle) {
        self.world_keys.clear();
        if let Some(focus) = self.focus.take() {
            session.with_services(move |services| {
                services.release_input(&focus.owner, &focus.claim);
            });
        }
        self.hovered = None;
    }

    fn focus(&mut self, view: View, event: &UIEvent, owner: DockWindow, session: &SessionHandle) {
        if self.focus.as_ref().is_some_and(|focus| focus.element == event.target()) {
            return;
        }
        self.release(session);
        let claim_owner = owner.clone();
        let claim = session.with_services(move |services| {
            services.claim_input(
                claim_owner,
                match view {
                    View::World => InputContext::Viewport,
                    View::Game => InputContext::Game,
                },
            )
        });
        if let Some(claim) = claim {
            self.focus = Some(Focus {
                view,
                element: event.target(),
                window: event.window().value(),
                owner,
                claim,
            });
        }
    }

    pub fn handle(
        &mut self,
        event: &UIEvent,
        owner: Option<&DockWindow>,
        doc: &Document<'_>,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let view = View::named(event.authored_id());
        // Only another element taking focus ends the claim: a press on
        // something that takes no focus, such as the tool pill or a
        // hierarchy row, leaves the World View its keys, as in Slint.
        if event.event_type() == "focus" && self.focus.as_ref().is_some_and(|focus| focus.element != event.target()) {
            self.release(session);
        }
        if matches!(event.event_type(), "blur" | "pointercancel")
            && self.focus.as_ref().is_some_and(|focus| focus.element == event.target())
        {
            self.release(session);
            return Some(Ok(()));
        }
        if let Some(result) = self.game.handle(event, doc, session) {
            return Some(result);
        }
        let view = view?;
        if Some(event.target()) != doc.get_element_by_id(view.input()).map(|el| el.entity()) {
            return Some(Ok(()));
        }
        match event.event_type() {
            "pointerenter" => self.hovered = Some((view, event.window().value(), event.target())),
            "pointerleave" => {
                if self.hovered.is_some_and(|(_, _, source)| source == event.target()) {
                    self.hovered = None;
                }
            }
            "focus" | "pointerdown" => {
                self.focus(view, event, owner?.clone(), session);
                self.hovered = Some((view, event.window().value(), event.target()));
            }
            _ => {}
        }
        if let Some(result) = pointer::handle(view, event, doc, session) {
            return Some(result);
        }
        Some(Ok(()))
    }
}
