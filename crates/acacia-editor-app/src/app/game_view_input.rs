use std::cell::RefCell;
use std::rc::Rc;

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
    let game_view = surface.global::<GameViewContract>();

    game_view.on_game_view_pointer({
        let input = Rc::clone(input);
        let context = context.clone();
        let handle = surface.handle();
        move |button, kind, x, y| {
            let (bx, by) =
                game_view_point_to_buffer_px(&handle, context.render().game_view_size(), x, y);
            input.borrow_mut().forward_game_pointer(
                &mut context.session().borrow_mut(),
                [bx, by],
                Some((button.as_str(), kind.as_str())),
            );
        }
    });

    game_view.on_game_view_moved({
        let input = Rc::clone(input);
        let context = context.clone();
        let handle = surface.handle();
        move |x, y| {
            let (bx, by) =
                game_view_point_to_buffer_px(&handle, context.render().game_view_size(), x, y);
            input.borrow_mut().forward_game_pointer(
                &mut context.session().borrow_mut(),
                [bx, by],
                None,
            );
        }
    });

    game_view.on_game_view_key({
        let input = Rc::clone(input);
        let context = context.clone();
        move |text, pressed| {
            input.borrow_mut().forward_game_key(
                &mut context.session().borrow_mut(),
                text.as_str(),
                pressed,
            );
        }
    });
}
