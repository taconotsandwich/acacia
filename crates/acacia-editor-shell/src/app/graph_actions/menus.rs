use super::super::{
    action_surface::ActionSurface, command_helpers::run_command, graph_surface::project_menus,
    ActionContext,
};
use slint::ComponentHandle;

pub(super) fn wire_menus(surface: ActionSurface<'_>, actions: &ActionContext) {
    let graph = surface.global::<crate::GraphContract>();
    graph.on_graph_open_context({
        let actions = actions.clone();
        let owner = surface.window_id();
        let weak = surface.main_window().as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return "".into();
            };
            let (kind, result) = actions.graph_surface().open_context(
                &mut actions.session().borrow_mut(),
                &owner,
                [x, y],
            );
            if let Some(result) = result {
                run_command(&actions, &window, |_| result);
            }
            kind.into()
        }
    });
    graph.on_graph_context_command({
        let actions = actions.clone();
        let owner = surface.window_id();
        let weak = surface.main_window().as_weak();
        move |action| {
            use acacia_editor_host::graph_surface::ContextAction;
            let action = match action.as_str() {
                "copy" => ContextAction::Copy,
                "duplicate" => ContextAction::Duplicate,
                "delete" => ContextAction::Delete,
                "disconnect" => ContextAction::Disconnect,
                _ => return,
            };
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions
                    .graph_surface()
                    .context_command(session, &owner, action)
            });
        }
    });
    graph.on_graph_open_create({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move |x, y| {
            actions
                .graph_surface()
                .open_create(&actions.session().borrow(), &owner, [x, y]);
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_close_create({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move || {
            actions.graph_surface().close_create(&owner);
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_create_filter_changed({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move |filter| {
            actions.graph_surface().filter_create(&owner, &filter);
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_create_highlight_changed({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move |index| {
            actions.graph_surface().highlight_create(&owner, index);
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_close_enum({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move || {
            actions.graph_surface().close_enum(&owner);
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_enum_highlight_changed({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move |index| {
            actions.graph_surface().highlight_enum(&owner, index);
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_open_enum({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        move |node, property, x, y| {
            actions.graph_surface().open_enum(
                &actions.session().borrow(),
                &owner,
                &node,
                &property,
                [x, y],
            );
            handle.with_graph(|graph| {
                project_menus(&graph, &actions.graph_surface().menu_view(&owner))
            });
        }
    });
    graph.on_graph_create_node({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        let weak = surface.main_window().as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions
                    .graph_surface()
                    .create_from_palette(session, &owner, Some(&kind))
            });
            handle.give_root_focus();
        }
    });
    graph.on_graph_create_highlighted({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        let weak = surface.main_window().as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions
                    .graph_surface()
                    .create_from_palette(session, &owner, None)
            });
            handle.give_root_focus();
        }
    });
    graph.on_graph_enum_field_select({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        let weak = surface.main_window().as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions
                    .graph_surface()
                    .choose_enum(session, &owner, Some(&value))
            });
            handle.give_root_focus();
        }
    });
    graph.on_graph_enum_accept({
        let actions = actions.clone();
        let owner = surface.window_id();
        let handle = surface.handle();
        let weak = surface.main_window().as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions.graph_surface().choose_enum(session, &owner, None)
            });
            handle.give_root_focus();
        }
    });
}
