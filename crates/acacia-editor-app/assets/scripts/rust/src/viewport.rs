use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::{input_focus::InputContext, session_thread::SessionHandle};
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{UiActionKind, UiElementId};

use crate::elements::Elements;

mod cursor;
pub(crate) mod game_view;
mod keyboard;
mod pointer;
pub(crate) mod toolbar;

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
    element: UiElementId,
    window: u64,
    owner: DockWindow,
    claim: String,
}

#[derive(Clone, Default)]
pub(crate) struct Viewport {
    focus: Option<Focus>,
    hovered: Option<(View, u64, UiElementId)>,
    cursor: cursor::GameCursor,
    pub game: game_view::GameView,
}

impl Viewport {
    pub fn release(&mut self, session: &SessionHandle) {
        if let Some(focus) = self.focus.take() {
            session.with_services(move |services| {
                services.release_input(&focus.owner, &focus.claim);
            });
        }
        self.hovered = None;
    }

    fn focus(
        &mut self,
        view: View,
        event: &UiActionEvent,
        owner: DockWindow,
        session: &SessionHandle,
    ) {
        if self
            .focus
            .as_ref()
            .is_some_and(|focus| focus.element == event.source())
        {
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
        event: &UiActionEvent,
        owner: Option<&DockWindow>,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let view = View::named(event.authored_id());
        // Only another element taking focus ends the claim: a press on
        // something that takes no focus, such as the tool pill or a
        // hierarchy row, leaves the World View its keys, as in Slint.
        if matches!(event.kind(), UiActionKind::Focus)
            && self
                .focus
                .as_ref()
                .is_some_and(|focus| focus.element != event.source())
        {
            self.release(session);
        }
        if matches!(
            event.kind(),
            UiActionKind::Blur | UiActionKind::Unmounted | UiActionKind::PointerCancel
        ) && self
            .focus
            .as_ref()
            .is_some_and(|focus| focus.element == event.source())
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
        match event.kind() {
            UiActionKind::PointerEnter => {
                self.hovered = Some((view, event.window(), event.source()))
            }
            UiActionKind::PointerExit => self.hovered = None,
            UiActionKind::Focus | UiActionKind::PointerDown => {
                // A click into the Game View gives the game back the cursor
                // Escape freed.
                if view == View::Game && matches!(event.kind(), UiActionKind::PointerDown) {
                    self.cursor.click();
                }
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
