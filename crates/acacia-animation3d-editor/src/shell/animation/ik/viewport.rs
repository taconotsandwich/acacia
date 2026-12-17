use crate::ik_authoring::{IKHandle, IKPanelView};
use crate::session::IKEditing;
use acacia_editor_host::{game_view_metrics::panel_point_to_buffer_px, session_thread::SessionHandle};
use acacia_graph::VariableId;
use acacia_ui_api::{UIActionPayloadData, UIEventId, UIEventPhase, UIPointerButton};
use acacia_ui_script::UIActionEvent;
use acacia_window::{WindowId, WindowInputFrames};
use glam::Vec3;

use super::{IKPanel, run};

/// How far from a target, in pixels of the preview, a press still takes it.
const GRAB_RADIUS: f32 = 12.0;

/// A target under the pointer. It moves in the plane facing the camera through
/// where it stood, so the drag follows the pointer from any angle.
#[derive(Clone)]
pub(super) struct Grab {
    variable: VariableId,
    anchor: Vec3,
    normal: Vec3,
    /// Where the preview had it before the press, if the preview had moved it.
    restore: Option<[f64; 3]>,
    window: u64,
}

impl IKPanel {
    pub(in crate::shell::animation) fn preview_pointer(
        &mut self,
        event: &UIActionEvent,
        bounds: [f32; 4],
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if event.authored_id() != "asset-preview-input" {
            return None;
        }
        if matches!(
            event.what(),
            (UIEventId::Press, UIEventPhase::Cancel)
                | (UIEventId::Focus, UIEventPhase::End)
                | (UIEventId::Mount, UIEventPhase::End)
        ) {
            let grab = self.grab.take()?;
            return restore(grab, session);
        }
        let Some(UIActionPayloadData::Pointer(pointer)) = event.payload() else {
            return None;
        };
        let point = [pointer.window_x, pointer.window_y];
        match event.what() {
            (UIEventId::Press, UIEventPhase::Start) if pointer.button == UIPointerButton::Primary => {
                self.grab = press(point, bounds, event.window(), session);
                self.grab.as_ref().map(|_| Ok(()))
            }
            (UIEventId::Hover, UIEventPhase::Update) => {
                let grab = self.grab.as_ref()?;
                let position = plane_point(grab, point, bounds, session)?;
                let variable = grab.variable;
                run(session, move |session| {
                    Ok(session.move_ik_target(variable, Some(position)))
                })
            }
            (UIEventId::Press, UIEventPhase::End) if pointer.button == UIPointerButton::Primary => {
                self.grab.take().map(|_| Ok(()))
            }
            _ => None,
        }
    }

    pub(super) fn cancel_grab_on_escape(&mut self, frames: &WindowInputFrames, session: &SessionHandle) {
        let escaped = self.grab.as_ref().is_some_and(|grab| {
            frames.get(WindowId(grab.window)).is_some_and(|frame| {
                frame
                    .key_transitions()
                    .iter()
                    .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
            })
        });
        if escaped && let Some(grab) = self.grab.take() {
            restore(grab, session);
        }
    }
}

fn restore(grab: Grab, session: &SessionHandle) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
    run(session, move |session| {
        Ok(session.move_ik_target(grab.variable, grab.restore))
    })
}

/// The preview's render-buffer pixel under a window point.
fn buffer_point(point: [f32; 2], bounds: [f32; 4], session: &SessionHandle) -> Option<[f32; 2]> {
    let size = session.with_services(|services| services.render().asset_preview_size())?;
    let (x, y) = panel_point_to_buffer_px(
        bounds[2],
        bounds[3],
        1.0,
        size.0,
        size.1,
        point[0] - bounds[0],
        point[1] - bounds[1],
    );
    Some([x, y])
}

fn press(point: [f32; 2], bounds: [f32; 4], window: u64, session: &SessionHandle) -> Option<Grab> {
    let snapshot = session.read().snapshot;
    let view = snapshot.extensions.get::<IKPanelView>()?;
    let handles = view.pose.as_ref()?.handles.clone();
    let [x, y] = buffer_point(point, bounds, session)?;
    let (handle, ray) = session.with_services(move |services| {
        let render = services.render();
        let near = |handle: &&IKHandle| {
            let [px, py] = render.asset_preview_screen_point(handle.position)?;
            let distance = (px as f32 - x).hypot(py as f32 - y);
            (distance <= GRAB_RADIUS).then_some(distance)
        };
        let handle = handles
            .iter()
            .filter(|handle| near(handle).is_some())
            .min_by(|a, b| near(a).partial_cmp(&near(b)).unwrap_or(std::cmp::Ordering::Equal))
            .cloned();
        handle.map(|handle| (handle, render.asset_preview_ray(x, y)))
    })??;
    Some(Grab {
        variable: handle.variable,
        anchor: Vec3::from_array(handle.position),
        normal: Vec3::from_array(ray.1),
        restore: view.moved.get(&handle.variable).copied(),
        window,
    })
}

fn plane_point(grab: &Grab, point: [f32; 2], bounds: [f32; 4], session: &SessionHandle) -> Option<[f64; 3]> {
    let [x, y] = buffer_point(point, bounds, session)?;
    let (origin, direction) = session.with_services(move |services| services.render().asset_preview_ray(x, y))?;
    let (origin, direction) = (Vec3::from_array(origin), Vec3::from_array(direction));
    let facing = direction.dot(grab.normal);
    if facing.abs() <= f32::EPSILON {
        return None;
    }
    let along = (grab.anchor - origin).dot(grab.normal) / facing;
    Some((origin + direction * along).as_dvec3().to_array())
}
