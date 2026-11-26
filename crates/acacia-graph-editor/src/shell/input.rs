use acacia_editor::{dock::controller::DockWindow, session::EditorCommandStatus};
use acacia_editor_host::{
    graph_projection::{GraphRect, MinimapTransform, minimap_fit_region},
    graph_surface::gesture::{GraphGesture, GraphGesturePreview, GraphPress, zoom_graph_at},
    input_focus::InputContext,
    session_thread::SessionHandle,
};
use acacia_ui::script::{UiActionEvent, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton,
    UiPropertyId,
};
use acacia_window::{WindowId, WindowInputFrames, WindowWheelUnit, Windows};

use super::Graph;
use acacia_editor_ui::elements::Elements;

#[derive(Clone)]
struct Focus {
    element: UiElementId,
    window: u64,
    owner: DockWindow,
    claim: String,
}

#[derive(Clone)]
struct Capture {
    source: UiElementId,
    window: u64,
    button: UiPointerButton,
    context: (acacia_core::AssetId, u64),
    minimap: Option<(MinimapTransform, [f32; 2])>,
    owns_access: bool,
}

#[derive(Clone, Default)]
pub(super) struct Input {
    gesture: GraphGesture,
    capture: Option<Capture>,
    focus: Option<Focus>,
    hovered: Option<(u64, UiElementId)>,
    cursor: [f32; 2],
    last_click: Option<(f64, [f32; 2])>,
    canvas_click: bool,
    pub preview: GraphGesturePreview,
    pub access: Vec<(UiElementId, bool)>,
    pub focus_canvas: Option<UiElementId>,
    pub hovered_port: Option<String>,
    pub rejected_port: Option<(String, f64)>,
}

impl Input {
    fn claim_focus(
        &mut self,
        element: UiElementId,
        window: u64,
        owner: DockWindow,
        session: &SessionHandle,
    ) -> Option<()> {
        self.release_focus(session);
        let claim_owner = owner.clone();
        let claim = session.with_services(move |services| {
            services.claim_input(claim_owner, InputContext::Graph)
        })?;
        self.focus = Some(Focus {
            element,
            window,
            owner,
            claim,
        });
        Some(())
    }

    fn cancel_capture(&mut self) -> bool {
        self.canvas_click = false;
        self.gesture.cancel();
        self.preview = Default::default();
        if let Some(capture) = self.capture.take() {
            if capture.owns_access {
                self.access.push((capture.source, false));
            }
            true
        } else {
            false
        }
    }

    /// Whether this click lands on the last, near it in time and place. One that
    /// does not starts the count over.
    pub(super) fn second_click(&mut self, now: f64, point: [f32; 2]) -> bool {
        let double = self.last_click.take().is_some_and(|(previous, origin)| {
            now - previous <= 0.35
                && (point[0] - origin[0]).abs() <= 4.0
                && (point[1] - origin[1]).abs() <= 4.0
        });
        if !double {
            self.last_click = Some((now, point));
        }
        double
    }

    fn release_focus(&mut self, session: &SessionHandle) -> bool {
        let Some(focus) = self.focus.take() else {
            return false;
        };
        session.with_services(move |services| services.release_input(&focus.owner, &focus.claim));
        true
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        session: &SessionHandle,
        changed: bool,
        now: f64,
    ) -> bool {
        let expired = self
            .rejected_port
            .as_ref()
            .is_some_and(|(_, until)| now >= *until);
        if expired || changed {
            self.rejected_port = None;
        }
        let context = session
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .map(|graph| (graph.asset_id, graph.revision));
        let cancelled = self.capture.as_ref().is_some_and(|capture| {
            changed
                || context != Some(capture.context)
                || snapshot
                    .element(capture.source)
                    .is_some_and(|element| !element.visible.get())
                // The drag outlives its window's focus, as Slint's press does:
                // the platform still reports the release to this window.
                || frames.get(WindowId(capture.window)).is_some_and(|frame| {
                    frame
                        .key_transitions()
                        .iter()
                        .any(|key| key.pressed && key.control_path == "Keyboard/Escape")
                })
        });
        if cancelled {
            self.cancel_capture();
        }
        let lost = self.focus.as_ref().is_some_and(|focus| {
            context.is_none()
                || snapshot
                    .element(focus.element)
                    .is_none_or(|element| !element.visible.get())
                // Slint lets the graph's keyboard claim go when its window
                // loses focus (`clear_window_input`); a press in a window
                // without focus keeps it for when the window gets focus.
                || frames
                    .get(WindowId(focus.window))
                    .is_some_and(|frame| frame.focus_lost())
        });
        if lost {
            self.release_focus(session);
            self.hovered_port = None;
        }
        cancelled || lost || expired
    }
}

impl Graph {
    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        self.input.hovered = None;
        self.input.hovered_port = None;
        self.input.rejected_port = None;
        self.edit_target = None;
        self.input.last_click = None;
        let cancelled = self.input.cancel_capture();
        let edited = self.editing.cancel();
        let slider = self.sliders.cancel();
        let plane = self.plane.cancel(&mut self.input.access);
        let menu = self.menus.cancel(session);
        self.input.release_focus(session) || cancelled || edited || slider || plane || menu
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        owner: Option<&DockWindow>,
        snapshot: &UiPresentationSnapshot,
        elements: &Elements,
        session: &SessionHandle,
        now: f64,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if let Some(owner) = owner {
            self.menus.owner = Some(owner.clone());
        }
        if let Some(result) = self
            .sliders
            .handle(event, session, now, snapshot, &self.items)
            .or_else(|| self.editing.handle(event, session))
        {
            if matches!(
                event.what(),
                (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Press, UiEventPhase::Start)
            ) {
                self.input.release_focus(session);
            }
            return Some(result);
        }
        if let Some(result) = self
            .menus
            .handle(event, session, self.bounds)
            .or_else(|| self.handle_list(event, session))
            .or_else(|| self.handle_open(event, session))
            .or_else(|| self.handle_region(event, session))
            .or_else(|| self.handle_plane(event, session))
            .or_else(|| self.handle_variable(event, session))
        {
            return Some(result);
        }
        let canvas_control = matches!(
            id,
            "graph-canvas" | "graph-node" | "graph-port" | "graph-minimap"
        );
        if event.what() == (UiEventId::Hover, UiEventPhase::Start) && canvas_control {
            self.input.hovered = Some((event.window(), event.source()));
            self.input.hovered_port = (id == "graph-port")
                .then(|| {
                    event
                        .item_text_key()?
                        .strip_prefix("port:")
                        .map(str::to_owned)
                })
                .flatten();
        }
        if event.what() == (UiEventId::Hover, UiEventPhase::End)
            && self.input.hovered == Some((event.window(), event.source()))
        {
            self.input.hovered = None;
            self.input.hovered_port = None;
        }
        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Start) | (UiEventId::Focus, UiEventPhase::Start)
        ) && !canvas_control
        {
            self.input.release_focus(session);
        }
        if !id.starts_with("graph-") {
            return None;
        }
        if event.what() == (UiEventId::Focus, UiEventPhase::End)
            && self
                .input
                .focus
                .as_ref()
                .is_some_and(|focus| focus.element == event.source())
        {
            self.input.release_focus(session);
        }
        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            return Some({
                self.cancel(session);
                Ok(())
            });
        }
        let panel = self.panel.as_ref()?;
        if session
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .map(|graph| (graph.asset_id, graph.revision))
            != Some((panel.asset, panel.revision))
        {
            self.input.cancel_capture();
            return Some(Ok(()));
        }
        if self.bounds[2] <= 0.0 || self.bounds[3] <= 0.0 {
            return None;
        }
        if event.what() == (UiEventId::Focus, UiEventPhase::Start) && id == "graph-canvas" {
            self.edit_target = Some(panel.asset);
            self.input
                .claim_focus(event.source(), event.window(), owner?.clone(), session)?;
            return Some(Ok(()));
        }
        if event.what() == (UiEventId::Command, UiEventPhase::End)
            || event.changed() == Some(UiPropertyId::VALUE)
        {
            return self.toolbar(event, session);
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        let point = [
            pointer.window_x - self.bounds[0],
            pointer.window_y - self.bounds[1],
        ];
        if canvas_control {
            self.input.cursor = point;
        }
        if canvas_control
            && matches!(
                event.what(),
                (UiEventId::Hover, UiEventPhase::Start) | (UiEventId::Hover, UiEventPhase::End)
            )
        {
            return Some(Ok(()));
        }
        if event.what() == (UiEventId::Click, UiEventPhase::End)
            && id == "graph-canvas"
            && pointer.button == UiPointerButton::Primary
            && std::mem::take(&mut self.input.canvas_click)
        {
            let surface = [
                (point[0] - panel.pan[0]) / panel.zoom,
                (point[1] - panel.pan[1]) / panel.zoom,
            ];
            let blank = session.with_services(move |services| {
                services.graph_surface().hit_at(surface).kind.is_empty()
            })?;
            if blank && self.input.second_click(now, point) {
                self.menus.open_create(session, point);
            }
            return Some(Ok(()));
        }
        if event.what() == (UiEventId::Press, UiEventPhase::Start) && canvas_control {
            self.edit_target = Some(panel.asset);
            if id == "graph-minimap" && pointer.button != UiPointerButton::Primary {
                return None;
            }
            self.input.cancel_capture();
            let owner = owner?.clone();
            let canvas = elements.get("graph-canvas")?;
            self.input
                .claim_focus(canvas, event.window(), owner, session)?;
            self.input.focus_canvas = Some(canvas);
            let minimap = if id == "graph-minimap" {
                let rect = snapshot
                    .element(elements.get("graph-minimap")?)?
                    .rect
                    .get()?;
                let viewport = GraphRect {
                    x: -panel.pan[0] / panel.zoom,
                    y: -panel.pan[1] / panel.zoom,
                    width: self.bounds[2] / panel.zoom,
                    height: self.bounds[3] / panel.zoom,
                };
                Some((
                    super::geometry::minimap_fit(
                        minimap_fit_region(panel.content, viewport),
                        [rect.width.get(), rect.height.get()],
                    ),
                    [rect.x, rect.y],
                ))
            } else {
                None
            };
            let press = match pointer.button {
                UiPointerButton::Secondary | UiPointerButton::Auxiliary => GraphPress::Pan {
                    context_menu: pointer.button == UiPointerButton::Secondary,
                },
                UiPointerButton::Primary if minimap.is_some() => GraphPress::Center {
                    viewport: [self.bounds[2], self.bounds[3]],
                },
                UiPointerButton::Primary => match event.item_text_key() {
                    // An edge's card wears the node's button and presses as the
                    // canvas does, which finds the edge under it.
                    Some(key) if id == "graph-node" => key
                        .strip_prefix("node:")
                        .map_or(GraphPress::Canvas, |node| GraphPress::Node(node.into())),
                    Some(key) if id == "graph-port" => {
                        GraphPress::Port(key.strip_prefix("port:")?.into())
                    }
                    _ => GraphPress::Canvas,
                },
                _ => return None,
            };
            let point = minimap.map_or(point, |map| {
                map_point(map, [pointer.window_x, pointer.window_y])
            });
            let additive = event.modifiers().contains(UiActionModifiers::SHIFT)
                || event.modifiers().contains(UiActionModifiers::CONTROL);
            let mut gesture = std::mem::take(&mut self.input.gesture);
            let (gesture, preview, context) = session.with_services(move |services| {
                let session = services.session().borrow();
                let context = session
                    .graph_snapshot()
                    .map(|graph| (graph.asset_id, graph.revision));
                let preview =
                    gesture.begin(&session, services.graph_surface(), press, point, additive);
                (gesture, preview, context)
            })?;
            self.input.gesture = gesture;
            self.input.preview = preview;
            let owns_access =
                event.source() != canvas && Some(event.source()) != elements.get("graph-minimap");
            self.input.capture = Some(Capture {
                source: event.source(),
                window: event.window(),
                button: pointer.button,
                context: context?,
                minimap,
                owns_access,
            });
            if owns_access {
                self.input.access.push((event.source(), true));
            }
            return Some(Ok(()));
        }
        let capture = self.input.capture.as_ref()?;
        if capture.source != event.source() || capture.window != event.window() {
            return None;
        }
        let point = capture.minimap.map_or(point, |map| {
            map_point(map, [pointer.window_x, pointer.window_y])
        });
        let mut gesture = std::mem::take(&mut self.input.gesture);
        if event.what() == (UiEventId::Hover, UiEventPhase::Update) {
            let (gesture, preview) = session.with_services(move |services| {
                let preview = gesture.update(services.graph_surface(), point);
                (gesture, preview)
            })?;
            self.input.gesture = gesture;
            self.input.preview = preview;
            Some(Ok(()))
        } else if event.what() == (UiEventId::Press, UiEventPhase::End)
            && pointer.button == capture.button
        {
            let end = session.with_services(move |services| {
                let mut session = services.session().borrow_mut();
                let end = gesture.finish(&mut session, services.graph_surface(), point, false);
                if let Some(command) = &end.command {
                    services
                        .render()
                        .refresh_editor(&mut session, &command.refresh_hints);
                }
                end
            })?;
            self.input.cancel_capture();
            self.input.canvas_click = end.canvas_click;
            self.input.rejected_port =
                (!end.rejected_port.is_empty()).then_some((end.rejected_port, now + 0.24));
            if end.context_menu {
                self.menus.open_context(session, point);
            }
            let result = end
                .command
                .map_or(Ok(()), acacia_editor_ui::actions::result);
            Some(match end.node_click {
                Some(node) if result.is_ok() => self.node_clicked(node, point, now, session),
                _ => result,
            })
        } else {
            self.input.gesture = gesture;
            None
        }
    }

    pub fn keyboard(
        &mut self,
        frames: &WindowInputFrames,
        windows: Option<&Windows>,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if let Some(result) = self.menus.keyboard(frames, session) {
            return Some(result);
        }
        if let Some((window, _)) = self.input.hovered {
            let window = WindowId(window);
            if let (Some(frame), Some(_)) = (frames.get(window), self.panel.as_ref()) {
                let travel = acacia_editor_ui::wheel::travel(frame, windows, window)[1];
                // Slint's context menu holds every pointer event, the wheel
                // included, while it is open.
                if self.menus.current != Some("graph-context")
                    && travel != 0.0
                    && self.input.capture.is_none()
                    && self.bounds[2] > 0.0
                    && self.bounds[3] > 0.0
                {
                    // Every line down zooms in a step, the way Slint's graph
                    // takes a wheel, whether or not its window has the keyboard
                    // or loses it in this frame.
                    let step = 1.12f32.powf(-travel / WindowWheelUnit::LINE);
                    return Some(self.zoom(session, step, self.input.cursor));
                }
            }
        }
        let focus = self.input.focus.as_ref()?;
        if !snapshot
            .documents()
            .iter()
            .any(|document| document.focused.get() == Some(focus.element))
        {
            return None;
        }
        let frame = frames.get(WindowId(focus.window))?;
        if !frame.focused() || frame.focus_lost() {
            return None;
        }
        let key = frame.key_transitions().iter().find(|key| {
            key.pressed
                && !key.modifiers.alt
                && matches!(
                    key.control_path.as_str(),
                    "Keyboard/Delete"
                        | "Keyboard/Backspace"
                        | "Keyboard/Space"
                        | "Keyboard/KeyF"
                        | "Keyboard/KeyA"
                        | "Keyboard/Escape"
                )
        })?;
        let command = key.modifiers.control || key.modifiers.meta;
        match key.control_path.as_str() {
            "Keyboard/Delete" | "Keyboard/Backspace" if !command => {
                let result =
                    session.command(|session| session.delete_selected_graph_elements().0)?;
                // Slint drops this result (`graph_actions.rs` 107-118), so a
                // Delete with nothing selected says nothing.
                if result.status == EditorCommandStatus::NoOp {
                    return Some(Ok(()));
                }
                Some(acacia_editor_ui::actions::result(result))
            }
            "Keyboard/Space" if !command => {
                self.menus
                    .open_create(session, [self.bounds[2] / 2.0, self.bounds[3] / 2.0]);
                Some(Ok(()))
            }
            "Keyboard/KeyF" if !command => Some(self.frame_selection(session)),
            "Keyboard/KeyA" if command => Some(session.with_services(|services| {
                let elements = services.graph_surface().selectable_elements();
                acacia_editor_ui::actions::result(
                    services
                        .session()
                        .borrow_mut()
                        .select_graph_elements(elements, false),
                )
            })?),
            "Keyboard/Escape" => {
                self.input.cancel_capture();
                session.with_services(|services| services.graph_surface().clear_pending_port());
                Some(Ok(()))
            }
            _ => None,
        }
    }

    fn toolbar(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            let step = match id {
                "graph-zoom-in" => 1.2,
                "graph-zoom-out" => 1.0 / 1.2,
                "graph-frame" => return Some(self.frame_selection(session)),
                _ => return None,
            };
            return Some(self.zoom(session, step, [self.bounds[2] / 2.0, self.bounds[3] / 2.0]));
        }
        let UiActionPayloadData::Value(value) = event.payload()? else {
            return None;
        };
        let acacia_ui_api::UiValueData::Boolean(checked) = value.data().ok()? else {
            return None;
        };
        let checked = checked.get();
        match id {
            "graph-snap" => {
                session.with_services(move |services| {
                    services.graph_surface().set_snap_enabled(checked)
                })?;
            }
            "graph-map" => {
                session.with_services(move |services| {
                    services.graph_surface().set_minimap_visible(checked)
                })?;
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    fn frame_selection(&mut self, session: &SessionHandle) -> Result<(), String> {
        self.input.cancel_capture();
        let viewport = [self.bounds[2], self.bounds[3]];
        session
            .with_services(move |services| {
                acacia_editor_ui::actions::result(
                    services
                        .graph_surface()
                        .frame_selection(&mut services.session().borrow_mut(), viewport),
                )
            })
            .unwrap_or_else(|| Err("Graph services are unavailable".into()))
    }

    /// Scales the session's current zoom, not the frame's projection, so
    /// every step that lands in one frame counts.
    fn zoom(&mut self, session: &SessionHandle, step: f32, point: [f32; 2]) -> Result<(), String> {
        self.input.cancel_capture();
        session
            .with_session(move |session| {
                let Some(zoom) = session.graph_snapshot().map(|graph| graph.view.zoom) else {
                    return Ok(());
                };
                zoom_graph_at(session, zoom * step, point)
                    .map_or(Ok(()), acacia_editor_ui::actions::result)
            })
            .unwrap_or_else(|| Err("Graph services are unavailable".into()))
    }
}

fn map_point((transform, offset): (MinimapTransform, [f32; 2]), point: [f32; 2]) -> [f32; 2] {
    [
        transform.region.x + (point[0] - offset[0] - transform.offset[0]) / transform.scale,
        transform.region.y + (point[1] - offset[1] - transform.offset[1]) / transform.scale,
    ]
}
