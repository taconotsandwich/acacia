use acacia_core::Entity;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::{input_focus::InputContext, session_thread::SessionHandle};
use acacia_script_rs::{script::ScriptCtx, script::UIListener};
use acacia_ui_api::{UIElementId, UIEventId, UIEventPhase, UIListenerOptions};
use acacia_ui_script::{UIActionEvent, UIEvent, UIPresentationSnapshot};

use crate::{EditorShell, elements::Elements};

mod cursor;
mod declared;
pub(crate) mod game_view;
mod keyboard;
pub(crate) mod overlays;
mod pointer;
mod text_input;
pub(crate) mod toolbar;

pub(crate) fn listen_for_game_keys(ctx: &mut ScriptCtx<'_>, canvas: Entity, element: UIElementId) {
    let listener = UIListener::method(ctx, prevent_game_key_default);
    let _ = ctx.ui_presentation(canvas).add_event_listener(
        element,
        UIEventId::Key,
        UIEventPhase::Start,
        UIListenerOptions {
            capture: false.into(),
            passive: false.into(),
            once: false.into(),
        },
        listener,
    );
}

fn prevent_game_key_default(_: &mut EditorShell, event: &mut UIEvent<'_>, ctx: &mut ScriptCtx<'_>) {
    // Keep editor navigation from taking focus before the Game View routes
    // the physical key to the game.
    if ctx
        .resource::<SessionHandle>()
        .is_some_and(|session| session.read().snapshot.play_session_state.is_active())
    {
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
    element: UIElementId,
    window: u64,
    owner: DockWindow,
    claim: String,
}

#[derive(Clone, Default)]
pub(crate) struct Viewport {
    focus: Option<Focus>,
    hovered: Option<(View, u64, UIElementId)>,
    cursor: cursor::GameCursor,
    world_keys: std::collections::BTreeSet<String>,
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

    fn focus(&mut self, view: View, event: &UIActionEvent, owner: DockWindow, session: &SessionHandle) {
        if self.focus.as_ref().is_some_and(|focus| focus.element == event.source()) {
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
                element: event.source(),
                window: event.window(),
                owner,
                claim,
            });
        }
    }

    pub fn handle(
        &mut self,
        event: &UIActionEvent,
        owner: Option<&DockWindow>,
        snapshot: &UIPresentationSnapshot,
        elements: &Elements,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let view = View::named(event.authored_id());
        // Only another element taking focus ends the claim: a press on
        // something that takes no focus, such as the tool pill or a
        // hierarchy row, leaves the World View its keys, as in Slint.
        if matches!(event.what(), (UIEventId::Focus, UIEventPhase::Start))
            && self.focus.as_ref().is_some_and(|focus| focus.element != event.source())
        {
            self.release(session);
        }
        if matches!(
            event.what(),
            (UIEventId::Focus, UIEventPhase::End)
                | (UIEventId::Mount, UIEventPhase::End)
                | (UIEventId::Press, UIEventPhase::Cancel)
        ) && self.focus.as_ref().is_some_and(|focus| focus.element == event.source())
        {
            self.release(session);
            return Some(Ok(()));
        }
        if let Some(result) = self.game.handle(event, snapshot, session) {
            return Some(result);
        }
        let view = view?;
        if Some(event.source()) != elements.get(view.input()) {
            return Some(Ok(()));
        }
        match event.what() {
            (UIEventId::Hover, UIEventPhase::Start) => self.hovered = Some((view, event.window(), event.source())),
            (UIEventId::Hover, UIEventPhase::End) => {
                if self.hovered.is_some_and(|(_, _, source)| source == event.source()) {
                    self.hovered = None;
                }
            }
            (UIEventId::Focus, UIEventPhase::Start) | (UIEventId::Press, UIEventPhase::Start) => {
                self.focus(view, event, owner?.clone(), session);
                self.hovered = Some((view, event.window(), event.source()));
            }
            _ => {}
        }
        if let Some(result) = pointer::handle(view, event, snapshot, session) {
            return Some(result);
        }
        Some(Ok(()))
    }
}
