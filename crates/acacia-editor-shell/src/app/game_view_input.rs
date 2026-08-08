use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::GameViewContract;

use super::action_surface::ActionSurface;
use super::game_view::game_view_point_to_buffer_px;
use super::viewport_input::ViewportInput;
use super::viewport_play_input::{play_key_name, play_text_input, update_play_buttons};
use super::ActionContext;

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
            let buttons = {
                let mut input = input.borrow_mut();
                update_play_buttons(&mut input.play_buttons, button.as_str(), kind.as_str())
            };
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
            let buttons = input.borrow().play_buttons.clone();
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
            if pressed {
                if let Some(text_input) = play_text_input(text.as_str()) {
                    let _ = context.session().borrow_mut().send_play_text(&text_input);
                }
            }
            let Some(key) = play_key_name(text.as_str()) else {
                return;
            };
            let keys = {
                let mut input = input.borrow_mut();
                if pressed {
                    if !input.play_keys.iter().any(|held| held == &key) {
                        input.play_keys.push(key);
                    }
                } else {
                    input.play_keys.retain(|held| held != &key);
                }
                input.play_keys.clone()
            };
            let _ = context.session().borrow_mut().send_play_input(&keys);
        }
    });
}
