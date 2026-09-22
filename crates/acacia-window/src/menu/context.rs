use super::{BTreeMap, WindowId, WindowMenu, WindowMenus};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowContextMenuId(u64);

#[derive(Clone, Debug, PartialEq)]
pub struct WindowContextMenuRequest {
    pub id: WindowContextMenuId,
    pub window: WindowId,
    /// Logical pixels from the top-left of the native window's content area.
    pub position: [f64; 2],
    pub menu: WindowMenu,
    pub text_focused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowContextMenuResult {
    pub id: WindowContextMenuId,
    /// A chosen command, dismissal, or failure to present the native menu.
    pub result: Result<Option<String>, String>,
}

#[derive(Debug, Default)]
pub(super) struct ContextMenus {
    next: u64,
    current: BTreeMap<WindowId, (WindowContextMenuRequest, bool)>,
    results: BTreeMap<WindowId, Vec<WindowContextMenuResult>>,
}

impl ContextMenus {
    pub(super) fn remove(&mut self, window: WindowId) {
        self.current.remove(&window);
        self.results.remove(&window);
    }
}

impl WindowMenus {
    /// Queue one immutable menu for the native host. A replacement dismisses
    /// the previous request; delayed selections cannot invoke the replacement.
    pub fn open_context(
        &mut self,
        window: WindowId,
        position: [f64; 2],
        menu: WindowMenu,
        text_focused: bool,
    ) -> Option<WindowContextMenuId> {
        if !self.native || !menu.enabled || !position.iter().all(|value| value.is_finite()) {
            return None;
        }
        let next = self.contexts.next.checked_add(1)?;
        self.contexts.next = next;
        let id = WindowContextMenuId(next);
        let request = WindowContextMenuRequest {
            id,
            window,
            position,
            menu,
            text_focused,
        };
        if let Some((old, _)) = self.contexts.current.insert(window, (request, true)) {
            self.contexts
                .results
                .entry(window)
                .or_default()
                .push(WindowContextMenuResult {
                    id: old.id,
                    result: Ok(None),
                });
        }
        Some(id)
    }

    pub fn take_context_requests(&mut self) -> Vec<WindowContextMenuRequest> {
        self.contexts
            .current
            .values_mut()
            .filter_map(|(request, pending)| std::mem::take(pending).then(|| request.clone()))
            .collect()
    }

    /// Complete only the request that opened this menu and only an enabled
    /// command in that request. The application still validates its edit target.
    pub fn finish_context(
        &mut self,
        window: WindowId,
        id: WindowContextMenuId,
        result: Result<Option<String>, String>,
    ) -> bool {
        let Some((request, _)) = self.contexts.current.get(&window) else {
            return false;
        };
        if request.id != id
            || result
                .as_ref()
                .ok()
                .and_then(|command| command.as_deref())
                .is_some_and(|command| {
                    !request
                        .menu
                        .item(command)
                        .is_some_and(|item| item.enabled_for(request.text_focused))
                })
        {
            return false;
        }
        self.contexts.current.remove(&window);
        self.contexts
            .results
            .entry(window)
            .or_default()
            .push(WindowContextMenuResult { id, result });
        true
    }

    pub fn take_context_results(&mut self, window: WindowId) -> Vec<WindowContextMenuResult> {
        self.contexts.results.remove(&window).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WindowMenuEntry as Entry, WindowMenuItem};

    fn menu() -> WindowMenu {
        let mut text = WindowMenuItem::new("edit", "Edit", true);
        text.allow_in_text = false;
        let mut group = WindowMenu::new(
            "disabled",
            "Disabled",
            vec![Entry::Item(WindowMenuItem::new("child", "Child", true))],
        );
        group.enabled = false;
        WindowMenu::new(
            "context",
            "Context",
            vec![
                Entry::Item(WindowMenuItem::new("open", "Open", true)),
                Entry::Item(text),
                Entry::Menu(group),
            ],
        )
    }

    #[test]
    fn context_selection_belongs_to_its_request_and_window() {
        let mut menus = WindowMenus::default();
        assert!(menus
            .open_context(WindowId(2), [5.0, 9.0], menu(), false)
            .is_none());
        menus.set_native(true);
        let first = menus
            .open_context(WindowId(2), [5.0, 9.0], menu(), false)
            .unwrap();
        assert_eq!(menus.take_context_requests()[0].id, first);
        assert!(menus.take_context_requests().is_empty());
        let second = menus
            .open_context(WindowId(2), [7.0, 11.0], menu(), false)
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(
            menus.take_context_results(WindowId(2)),
            vec![WindowContextMenuResult {
                id: first,
                result: Ok(None)
            }]
        );
        assert!(!menus.finish_context(WindowId(2), first, Ok(Some("open".into()))));
        assert!(!menus.finish_context(WindowId(0), second, Ok(Some("open".into()))));
        assert!(menus.finish_context(WindowId(2), second, Ok(Some("open".into()))));
        assert!(!menus.finish_context(WindowId(2), second, Ok(Some("open".into()))));
        assert_eq!(
            menus.take_context_results(WindowId(2)),
            vec![WindowContextMenuResult {
                id: second,
                result: Ok(Some("open".into()))
            }]
        );
    }

    #[test]
    fn context_selection_rejects_disabled_commands_and_closed_windows() {
        let mut menus = WindowMenus::default();
        menus.set_native(true);
        let id = menus
            .open_context(WindowId(2), [0.0, 0.0], menu(), true)
            .unwrap();
        for command in ["edit", "child", "missing"] {
            assert!(!menus.finish_context(WindowId(2), id, Ok(Some(command.into()))));
        }
        assert!(menus.finish_context(WindowId(2), id, Ok(None)));
        assert_eq!(
            menus.take_context_results(WindowId(2)),
            vec![WindowContextMenuResult {
                id,
                result: Ok(None)
            }]
        );
        let id = menus
            .open_context(WindowId(2), [0.0, 0.0], menu(), false)
            .unwrap();
        menus.remove(WindowId(2));
        assert!(!menus.finish_context(WindowId(2), id, Ok(Some("open".into()))));
        assert!(menus.take_context_requests().is_empty());
        assert!(menus.take_context_results(WindowId(2)).is_empty());
    }
}
