use super::*;
use acacia_window::WindowMenus;

mod context;

impl AcaciaApp {
    pub(super) fn route_menu_shortcuts(&mut self) {
        #[cfg(not(target_os = "macos"))]
        {
            let inputs: Vec<_> = {
                let Some(inputs) = self.app.world.get_resource::<WindowInputFrames>() else {
                    return;
                };
                inputs
                    .iter()
                    .filter(|(_, input)| input.focused() && !input.key_transitions().is_empty())
                    .map(|(id, input)| (input.clone(), self.window_text_input_enabled(id)))
                    .collect()
            };
            if let Some(menus) = self.app.world.get_resource_mut::<WindowMenus>() {
                for (input, text_focused) in inputs {
                    menus.route_shortcut(&input, text_focused, false);
                }
            }
        }
    }

    pub(super) fn sync_native_menu(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let Some(menus) = self.app.world.get_resource::<WindowMenus>() else {
                return;
            };
            let window = self
                .windows
                .keys()
                .copied()
                .find(|id| self.window_focused(*id))
                .or(self.native_menu.window)
                .unwrap_or(PRIMARY_WINDOW_ID);
            let text_focused = self.window_text_input_enabled(window);
            if let Err(error) = self
                .native_menu
                .sync(window, menus.get(window), text_focused)
            {
                tracing::error!(%error, "could not publish native application menu");
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn activate_native_menu(&mut self, event: muda::MenuEvent) {
        if let Some((window, request, command)) =
            self.native_menu.context_actions.get(&event.id).cloned()
        {
            if self.windows.contains_key(&window) {
                if let Some(menus) = self.app.world.get_resource_mut::<WindowMenus>() {
                    if menus.finish_context(window, request, Ok(Some(command))) {
                        self.request_frame();
                    }
                }
            }
            return;
        }
        let Some((window, command)) = self.native_menu.actions.get(&event.id).cloned() else {
            return;
        };
        let text_focused = self.window_text_input_enabled(window);
        if self.windows.contains_key(&window) {
            if let Some(menus) = self.app.world.get_resource_mut::<WindowMenus>() {
                if menus.activate(window, &command, text_focused) {
                    self.request_frame();
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) use macos::NativeMenu;

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use acacia_window::{WindowMenu, WindowMenuEntry, WindowShortcut, WindowSystemMenuItem};
    use muda::{
        accelerator::{Accelerator, Code, Modifiers},
        CheckMenuItem, Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu,
    };

    #[derive(Default)]
    pub(in super::super) struct NativeMenu {
        pub(in super::super) window: Option<AcaciaWindowId>,
        source: Vec<WindowMenu>,
        text_focused: bool,
        menu: Option<Menu>,
        pub(in super::super) actions: HashMap<muda::MenuId, (AcaciaWindowId, String)>,
        pub(in super::super) context_actions:
            HashMap<muda::MenuId, (AcaciaWindowId, acacia_window::WindowContextMenuId, String)>,
    }

    impl NativeMenu {
        pub(in super::super) fn new(proxy: EventLoopProxy<AcaciaEvent>) -> Self {
            muda::MenuEvent::set_event_handler(Some(move |event| {
                let _ = proxy.send_event(AcaciaEvent::Menu(event));
            }));
            Self::default()
        }

        pub(in super::super) fn sync(
            &mut self,
            window: AcaciaWindowId,
            source: &[WindowMenu],
            text_focused: bool,
        ) -> muda::Result<()> {
            if self.window == Some(window)
                && self.source == source
                && self.text_focused == text_focused
            {
                return Ok(());
            }
            // Build the replacement completely before changing the OS menu.
            let menu = Menu::new();
            let mut actions = HashMap::new();
            for child in source {
                menu.append(&submenu(child, window, text_focused, &mut actions)?)?;
            }
            if let Some(previous) = self.menu.take() {
                previous.remove_for_nsapp();
            }
            if !source.is_empty() {
                menu.init_for_nsapp();
            }
            self.menu = Some(menu);
            self.window = Some(window);
            self.source = source.to_vec();
            self.text_focused = text_focused;
            self.actions = actions;
            Ok(())
        }
    }

    impl Drop for NativeMenu {
        fn drop(&mut self) {
            if let Some(menu) = self.menu.take() {
                menu.remove_for_nsapp();
            }
        }
    }

    pub(super) fn submenu(
        source: &WindowMenu,
        window: AcaciaWindowId,
        text_focused: bool,
        actions: &mut HashMap<muda::MenuId, (AcaciaWindowId, String)>,
    ) -> muda::Result<Submenu> {
        let menu = Submenu::new(&source.label, source.enabled);
        for entry in &source.entries {
            let item = match entry {
                WindowMenuEntry::Menu(child) => {
                    MenuItemKind::Submenu(submenu(child, window, text_focused, actions)?)
                }
                WindowMenuEntry::Separator => {
                    MenuItemKind::Predefined(PredefinedMenuItem::separator())
                }
                WindowMenuEntry::System(item) => MenuItemKind::Predefined(match item {
                    WindowSystemMenuItem::About => PredefinedMenuItem::about(None, None),
                    WindowSystemMenuItem::Services => PredefinedMenuItem::services(None),
                    WindowSystemMenuItem::Hide => PredefinedMenuItem::hide(None),
                    WindowSystemMenuItem::HideOthers => PredefinedMenuItem::hide_others(None),
                    WindowSystemMenuItem::ShowAll => PredefinedMenuItem::show_all(None),
                }),
                WindowMenuEntry::Item(item) => {
                    let enabled = item.enabled_for(text_focused);
                    let shortcut = item.shortcut.as_ref().and_then(accelerator);
                    let native = match item.checked {
                        Some(checked) => MenuItemKind::Check(CheckMenuItem::new(
                            &item.label,
                            enabled,
                            checked,
                            shortcut,
                        )),
                        None => {
                            MenuItemKind::MenuItem(MenuItem::new(&item.label, enabled, shortcut))
                        }
                    };
                    actions.insert(native.id().clone(), (window, item.id.clone()));
                    native
                }
            };
            match item {
                MenuItemKind::MenuItem(item) => menu.append(&item)?,
                MenuItemKind::Submenu(item) => menu.append(&item)?,
                MenuItemKind::Predefined(item) => menu.append(&item)?,
                MenuItemKind::Check(item) => menu.append(&item)?,
                MenuItemKind::Icon(item) => menu.append(&item)?,
            }
        }
        Ok(menu)
    }

    fn accelerator(shortcut: &WindowShortcut) -> Option<Accelerator> {
        let name = shortcut.key.strip_prefix("Keyboard/")?;
        let code = if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() {
            format!("Key{name}").parse::<Code>().ok()?
        } else if name.len() == 1 && name.as_bytes()[0].is_ascii_digit() {
            format!("Digit{name}").parse::<Code>().ok()?
        } else {
            name.parse::<Code>().ok()?
        };
        let mut modifiers = Modifiers::empty();
        if shortcut.primary {
            modifiers |= Modifiers::SUPER;
        }
        if shortcut.shift {
            modifiers |= Modifiers::SHIFT;
        }
        if shortcut.alt {
            modifiers |= Modifiers::ALT;
        }
        Some(Accelerator::new(Some(modifiers), code))
    }
}
