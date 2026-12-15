use std::sync::Arc;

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

/// Failure presenting a native context menu over a window.
#[derive(Clone, Debug)]
pub enum WindowContextMenuError {
    WindowClosed,
    UnsupportedPlatformWindow,
    WindowHandle(Arc<dyn std::error::Error + Send + Sync>),
    MenuBuild(Arc<dyn std::error::Error + Send + Sync>),
}

impl std::fmt::Display for WindowContextMenuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WindowClosed => f.write_str("The context menu's window closed."),
            Self::UnsupportedPlatformWindow => f.write_str("The context menu requires an AppKit window."),
            Self::WindowHandle(error) | Self::MenuBuild(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for WindowContextMenuError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WindowClosed | Self::UnsupportedPlatformWindow => None,
            Self::WindowHandle(error) | Self::MenuBuild(error) => Some(error.as_ref()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowContextMenuResult {
    pub id: WindowContextMenuId,
    /// A chosen command, dismissal, or failure to present the native menu.
    pub result: Result<Option<String>, WindowContextMenuError>,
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
        result: Result<Option<String>, WindowContextMenuError>,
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

    /// Remove and return the result for `id` on `window`, leaving any other
    /// context menu results on that window intact.
    pub fn take_context_result(
        &mut self,
        window: WindowId,
        id: WindowContextMenuId,
    ) -> Option<WindowContextMenuResult> {
        let results = self.contexts.results.get_mut(&window)?;
        let index = results.iter().position(|result| result.id == id)?;
        let taken = results.remove(index);
        if results.is_empty() {
            self.contexts.results.remove(&window);
        }
        Some(taken)
    }

    /// Whether `id` on `window` still has an open request or an unread result.
    pub fn has_context(&self, window: WindowId, id: WindowContextMenuId) -> bool {
        self.contexts
            .current
            .get(&window)
            .is_some_and(|(request, _)| request.id == id)
            || self
                .contexts
                .results
                .get(&window)
                .is_some_and(|results| results.iter().any(|result| result.id == id))
    }
}

#[cfg(test)]
#[path = "../tests/menu/context/mod.rs"]
mod tests;
