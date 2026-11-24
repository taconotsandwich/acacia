use crate::{
    EditorShell, dock::EditorDock, surfaces::EditorSurfaces, thumbnails::EditorThumbnails,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::ScriptCtx;
use acacia_window::{WindowCommands, WindowId, WindowInputFrames};

impl EditorShell {
    pub(super) fn next_frame_expiry(&self, now: f64, _session: &SessionHandle) -> Option<f64> {
        [
            self.notifications.next_expiry(now),
            #[cfg(feature = "editor-package-acacia-graph")]
            self.graph.next_expiry(now),
            self.menus.next_expiry(now),
            #[cfg(feature = "editor-package-acacia-animation2d")]
            self.animation.next_expiry(now, _session),
        ]
        .into_iter()
        .flatten()
        .reduce(f64::min)
    }

    pub(super) fn update_window_focus(
        &mut self,
        cx: &ScriptCtx,
        session: &SessionHandle,
        window: Option<WindowId>,
    ) -> bool {
        let current = (|| {
            let window = window?;
            let frames = cx.resource::<WindowInputFrames>()?;
            let input = frames.get(window)?;
            if !input.focused() || input.focus_lost() {
                return None;
            }
            let dock = cx.resource::<EditorDock>()?;
            let panel = self.panel_focus.panel(dock.frames.get(&window.0)?)?;
            let open = self
                .authoring
                .declarations
                .windows
                .iter()
                .find(|open| open.id == panel && open.instance != 0)?;
            Some((open.id.clone(), open.instance))
        })();
        if current == self.managed_focus {
            return false;
        }
        let previous = self.managed_focus.take().map(|focus| focus.0);
        self.managed_focus = current.clone();
        let current = current.map(|focus| focus.0);
        let _ = session.with_services(move |services| {
            services.focus_extension_window(previous.as_deref(), current.as_deref())
        });
        true
    }
}

impl acacia_script_rs::OnDisable for EditorShell {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
            self.dock.cancel(&mut dock);
        }
        self.asset_drag.cancel();
        let canvas = cx.entity();
        if let Some(mut thumbnails) = cx.resource_mut::<EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
        }
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
        }
        let session = cx.resource::<SessionHandle>().map(|handle| handle.clone());
        if let Some(session) = session {
            if let Some((previous, _)) = self.managed_focus.take() {
                let _ = session.with_services(move |services| {
                    services.focus_extension_window(Some(&previous), None)
                });
            }
            #[cfg(feature = "editor-package-acacia-graph")]
            {
                self.graph.cancel(&session);
            }
            #[cfg(feature = "editor-package-acacia-animation2d")]
            {
                self.animation.cancel(&session);
            }
            #[cfg(feature = "editor-package-acacia-timeline")]
            {
                self.notifications
                    .report(cx.elapsed(), self.timeline.cancel(&session));
            }
            self.assets.cancel(&session);
            self.tree_drag.cancel(&session);
            self.viewport.release(&session);
            if let Some(mut commands) = cx.resource_mut::<WindowCommands>() {
                self.viewport.hold_cursor(&session, &mut commands);
            }
            if let Some(mut text) = cx.resource_mut::<crate::game_text::GameTextInput>() {
                text.set(None);
            }
        }
    }
}
