use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::GameViewContract;

use super::action_surface::ActionSurface;
use super::game_view::game_view_point_to_buffer_px;
use super::ActionContext;
use acacia_editor_host::viewport_input::ViewportInput;

pub(super) fn wire_game_view_input(
    surface: ActionSurface<'_>,
    context: &ActionContext,
    input: &Rc<RefCell<ViewportInput>>,
) {
    let window = surface.main_window();
    let game_view = surface.global::<GameViewContract>();

    game_view.on_game_view_pointer({
        let input = Rc::clone(input);
        let context = context.clone();
        let weak = window.as_weak();
        move |button, kind, x, y| {
            if !context.session().borrow().play_session_state().is_active() {
                return;
            }
            let (bx, by) = match weak.upgrade() {
                Some(window) => game_view_point_to_buffer_px(&window, x, y),
                None => (x, y),
            };
            let buttons = input
                .borrow_mut()
                .game_pointer(button.as_str(), kind.as_str());
            let _ = context
                .session()
                .borrow_mut()
                .send_play_pointer(bx, by, &buttons);
        }
    });

    game_view.on_game_view_moved({
        let input = Rc::clone(input);
        let context = context.clone();
        let weak = window.as_weak();
        move |x, y| {
            if !context.session().borrow().play_session_state().is_active() {
                return;
            }
            let (bx, by) = match weak.upgrade() {
                Some(window) => game_view_point_to_buffer_px(&window, x, y),
                None => (x, y),
            };
            let buttons = input.borrow().play_buttons().to_vec();
            let _ = context
                .session()
                .borrow_mut()
                .send_play_pointer(bx, by, &buttons);
        }
    });

    game_view.on_game_view_key({
        let input = Rc::clone(input);
        let context = context.clone();
        move |text, pressed| {
            if !context.session().borrow().play_session_state().is_active() {
                return;
            }
            let update = input.borrow_mut().game_key(text.as_str(), pressed);
            if let Some(text) = update.text {
                let _ = context.session().borrow_mut().send_play_text(&text);
            }
            if let Some(keys) = update.keys {
                let _ = context.session().borrow_mut().send_play_input(&keys);
            }
        }
    });
}
