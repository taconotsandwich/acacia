use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    },
    session::{InspectorFieldEdit, WorldAssetTarget},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::{game_view_metrics::panel_point_to_buffer_px, session_thread::SessionHandle};
use acacia_ui_api::{UIActionPayloadData, UIElementId, UIEventId, UIEventPhase};
use acacia_ui_script::{UIActionEvent, UIPresentationCommands, UIPresentationSnapshot};
use acacia_window::WindowInputFrames;

use crate::{actions, elements::Elements};

#[derive(Clone)]
struct Capture {
    project: String,
    world: Option<String>,
    asset: String,
    path: String,
    source: UIElementId,
    window: u64,
}

impl Capture {
    fn matches(&self, snapshot: &EditorPanelSnapshot) -> bool {
        self.project == snapshot.project_path
            && self.world == snapshot.world_document_path
            && snapshot
                .assets
                .iter()
                .any(|asset| asset.id == self.asset && asset.path == self.path)
    }

    fn accepts(&self, event: &UIActionEvent, snapshot: &EditorPanelSnapshot) -> bool {
        match event.authored_id() {
            "hierarchy-row" | "world-input" => self.world.is_some(),
            "field-picker" => field(event, snapshot).is_some(),
            _ => false,
        }
    }
}

/// The editable asset field under the drag, as the session shows it now:
/// Slint's field reads its live row, whose stamp Play changes every tick.
fn field(event: &UIActionEvent, snapshot: &EditorPanelSnapshot) -> Option<InspectorRow> {
    InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot))
        .rows
        .into_iter()
        .find(|row| Some(row.key.as_str()) == event.item_text_key() && row.editable && row.editor_kind == "asset")
}

#[derive(Clone, Default)]
pub struct AssetDrag {
    capture: Option<Capture>,
    hover: Option<UIElementId>,
    styles: Vec<(UIElementId, bool)>,
}

impl AssetDrag {
    fn hover(&mut self, next: Option<UIElementId>) {
        if self.hover == next {
            return;
        }
        if let Some(previous) = self.hover.take() {
            self.styles.push((previous, false));
        }
        if let Some(next) = next {
            self.styles.push((next, true));
        }
        self.hover = next;
    }

    pub fn cancel(&mut self) -> bool {
        let active = self.capture.take().is_some();
        self.hover(None);
        active
    }

    pub fn observe(
        &mut self,
        snapshot: &UIPresentationSnapshot,
        frames: &WindowInputFrames,
        session: &SessionHandle,
    ) -> bool {
        let Some(capture) = &self.capture else {
            return false;
        };
        // The drag outlives its window's focus, as Slint's press does: the
        // platform still reports the release to this window.
        let cancelled = crate::presentation::escape_pressed(frames, capture.window, true);
        if cancelled
            || !capture.matches(&session.read().snapshot)
            || crate::presentation::element_hidden(snapshot, capture.source)
        {
            return self.cancel();
        }
        false
    }

    pub fn handle(
        &mut self,
        event: &UIActionEvent,
        snapshot: &UIPresentationSnapshot,
        elements: &Elements,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let UIActionPayloadData::Drag(drag) = event.payload()? else {
            return None;
        };
        if event.what() == (UIEventId::Drag, UIEventPhase::Start)
            && event.action.collection_view.get() == elements.get("assets")
            && event.authored_id() == "asset-entry"
        {
            self.cancel();
            let asset = event.item_text_key()?.strip_prefix("asset:")?;
            // Slint's tiles drag while Play runs too.
            let model = session.read().snapshot;
            let entry = model.assets.iter().find(|entry| entry.id == asset)?;
            self.capture = Some(Capture {
                project: model.project_path.clone(),
                world: model.world_document_path.clone(),
                asset: entry.id.clone(),
                path: entry.path.clone(),
                source: drag.source,
                window: event.window(),
            });
            return Some(Ok(()));
        }
        let capture = self.capture.as_ref()?;
        if capture.source != drag.source {
            return None;
        }
        let model = session.read().snapshot;
        if !capture.matches(&model) {
            self.cancel();
            return Some(Ok(()));
        }
        match event.what() {
            // A hierarchy row and an asset field light up under the drag;
            // Slint's viewport takes the drop without a highlight.
            (UIEventId::DragOver, UIEventPhase::Start) => {
                self.hover(
                    (capture.accepts(event, &model) && event.authored_id() != "world-input").then_some(event.source()),
                );
                Some(Ok(()))
            }
            // The next target hears the drag arrive before this one hears it
            // leave, so leaving darkens only the target still lit.
            (UIEventId::DragOver, UIEventPhase::Cancel) => {
                if self.hover == Some(event.source()) {
                    self.hover(None);
                }
                Some(Ok(()))
            }
            (UIEventId::Drag, UIEventPhase::End) | (UIEventId::Drag, UIEventPhase::Cancel) => {
                self.cancel();
                Some(Ok(()))
            }
            (UIEventId::DragOver, UIEventPhase::End) => {
                let accepted = capture.accepts(event, &model);
                let capture = self.capture.take().unwrap();
                self.hover(None);
                Some(if accepted {
                    drop_asset(capture, event, &model, snapshot, session)
                } else {
                    Ok(())
                })
            }
            _ => Some(Ok(())),
        }
    }

    pub fn publish(&mut self, commands: &mut UIPresentationCommands) {
        for (element, enabled) in self.styles.drain(..) {
            commands.set_class(element, "asset-drop-hover", enabled);
        }
    }
}

fn drop_asset(
    capture: Capture,
    event: &UIActionEvent,
    model: &EditorPanelSnapshot,
    snapshot: &UIPresentationSnapshot,
    session: &SessionHandle,
) -> Result<(), crate::actions::ShellActionError> {
    use crate::actions::ShellActionError;
    let result = match event.authored_id() {
        "hierarchy-row" => {
            let parent = event.item_text_key().map(str::to_owned);
            session.command(move |session| {
                session.drop_asset_into_world(
                    &capture.asset,
                    WorldAssetTarget::Hierarchy {
                        parent: parent.as_deref(),
                    },
                )
            })
        }
        "field-picker" => {
            let stamp = field(event, model)
                .ok_or_else(|| ShellActionError::refused("The field is unavailable."))?
                .stamp;
            session
                .command(move |session| session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(&capture.asset)))
        }
        "world-input" => {
            let rect = snapshot
                .element(event.source())
                .and_then(|element| element.rect.get())
                .ok_or_else(|| ShellActionError::refused("The viewport is unavailable."))?;
            let Some(UIActionPayloadData::Drag(drag)) = event.payload() else {
                return Err(ShellActionError::refused("The asset drag is unavailable."));
            };
            let point = [drag.facts.window_x - rect.x, drag.facts.window_y - rect.y];
            let position = session
                .with_services(move |services| {
                    let render = services.render();
                    let (width, height) = render.viewport_size();
                    let (x, y) = panel_point_to_buffer_px(
                        rect.width.get(),
                        rect.height.get(),
                        1.0,
                        width,
                        height,
                        point[0],
                        point[1],
                    );
                    render.viewport_drop_position(x, y)
                })
                .ok_or_else(|| ShellActionError::refused("Editor viewport services are unavailable."))?;
            session.command(move |session| {
                session.drop_asset_into_world(&capture.asset, WorldAssetTarget::Viewport { position })
            })
        }
        _ => return Ok(()),
    };
    result
        .map(actions::result)
        .unwrap_or_else(|| Err(ShellActionError::refused("The editor session stopped.")))
}
