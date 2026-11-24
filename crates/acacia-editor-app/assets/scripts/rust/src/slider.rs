use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionPayloadData, UiBindingId, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase,
    UiLengthPercentage, UiPointerButton, UiPropertyId, UiPropertyValue, UiPropertyValueData,
    UiValue, UiValueData,
};
use acacia_ui_controls::{
    pointer::{Effect, Event, PointerGesture, Policy},
    value_edit::{ValueContext, ValueEdit, ValueEffect, ValueEvent},
};
use acacia_window::{WindowId, WindowInputFrames, WindowMouseButton};

use crate::{elements::Elements, presentation};

#[derive(Clone)]
pub struct Slider {
    id: &'static str,
    edit: ValueEdit,
    gesture: PointerGesture,
    capture: Option<(UiElementId, u64)>,
    last_click: Option<(f64, [f32; 2])>,
    clicked: bool,
    cancelled: bool,
    draft: String,
    focus: Option<String>,
    blur: Option<u64>,
    knob: Option<[f32; 4]>,
    hold_value: bool,
    press_point: [f32; 2],
    restore: Option<(UiElementId, f32)>,
}

impl Slider {
    pub fn new(id: &'static str) -> Self {
        Self {
            id,
            edit: ValueEdit::default(),
            gesture: PointerGesture::default(),
            capture: None,
            last_click: None,
            clicked: false,
            cancelled: false,
            draft: String::new(),
            focus: None,
            blur: None,
            knob: None,
            hold_value: false,
            press_point: [0.0; 2],
            restore: None,
        }
    }

    pub fn cancel(&mut self, context: &ValueContext<'_>) -> Option<ValueEffect> {
        self.restore = None;
        if !self.edit.dragging && !self.edit.editing {
            return None;
        }
        self.cancelled = self.edit.dragging;
        self.gesture = PointerGesture::default();
        self.last_click = None;
        self.focus = None;
        // Slint tears the inline field down on every close and its focus goes
        // with it, so a field closed under the person never keeps the keyboard
        // -- or what they typed -- while it is hidden.
        self.blur = self
            .capture
            .filter(|_| self.edit.editing)
            .map(|(_, window)| window);
        Some(self.edit.transition(ValueEvent::Cancel, context))
    }

    pub fn measure(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        element: impl Fn(&str) -> Option<UiElementId>,
    ) {
        self.knob = element(&format!("{}-knob", self.id))
            .and_then(|element| snapshot.element(element))
            .filter(|element| element.visible.get())
            .and_then(|element| element.rect.get())
            .map(|rect| [rect.x, rect.y, rect.width.get(), rect.height.get()]);
    }

    pub fn observe(
        &mut self,
        context: &ValueContext<'_>,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        element: impl Fn(&str) -> Option<UiElementId>,
    ) -> Option<ValueEffect> {
        self.measure(snapshot, &element);
        let (source, window) = self.capture?;
        let frame = frames.get(WindowId(window));
        if self.cancelled
            && frame.is_none_or(|frame| !frame.buttons().contains(WindowMouseButton::Left))
        {
            self.cancelled = false;
        }
        let hidden = element(&format!("{}-host", self.id))
            .and_then(|element| snapshot.element(element))
            .is_none_or(|element| !element.visible.get());
        // A drag outlives its window's focus, as Slint's press does, while the
        // inline field closes when the window loses focus, as Slint's field
        // does when it loses the keyboard.
        let cancelled = frame.is_none_or(|frame| {
            self.edit.editing && frame.focus_lost()
                || self.edit.dragging
                    && frame
                        .key_transitions()
                        .iter()
                        .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
        });
        if hidden
            || cancelled
            || element(self.id) != Some(source)
            || self.edit.target != context.target
        {
            return self.cancel(context);
        }
        None
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        context: &ValueContext<'_>,
        now: f64,
    ) -> Option<ValueEffect> {
        if event.authored_id() == format!("{}-input", self.id) {
            if !self.edit.editing || self.edit.target != context.target {
                return None;
            }
            return Some(match event.what() {
                (UiEventId::Change, UiEventPhase::End)
                    if event.changed() == Some(UiPropertyId::TEXT) =>
                {
                    self.draft = event.text()?.into();
                    ValueEffect::default()
                }
                (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End) => {
                    if event.what() == (UiEventId::Submit, UiEventPhase::End) {
                        self.focus = Some(self.id.into());
                    }
                    self.edit
                        .transition(ValueEvent::Submit(&self.draft), context)
                }
                (UiEventId::Submit, UiEventPhase::Cancel) => {
                    self.focus = Some(self.id.into());
                    self.edit.transition(ValueEvent::CloseInput, context)
                }
                _ => return None,
            });
        }
        if event.authored_id() != self.id {
            return None;
        }
        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
        ) {
            return self.cancel(context);
        }
        if event.changed() == Some(UiPropertyId::VALUE) {
            if self.cancelled || self.edit.editing {
                return Some(ValueEffect::default());
            }
            let UiActionPayloadData::Value(value) = event.payload()? else {
                return None;
            };
            let UiValueData::Number(value) = value.data().ok()? else {
                return None;
            };
            let value = value as f32;
            if self.edit.dragging && self.hold_value {
                self.restore = Some((event.source(), context.value));
                return Some(ValueEffect::default());
            }
            return Some(if self.edit.dragging {
                self.edit.transition(ValueEvent::Move(value), context)
            } else {
                ValueEffect {
                    moved: None,
                    commit: Some(value),
                }
            });
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        let point = [pointer.window_x, pointer.window_y];
        match event.what() {
            (UiEventId::Press, UiEventPhase::Start)
                if pointer.button == UiPointerButton::Primary =>
            {
                self.cancelled = false;
                self.clicked = false;
                self.capture = Some((event.source(), event.window()));
                self.press_point = point;
                self.hold_value = self.knob.is_some_and(|[x, y, width, height]| {
                    point[0] >= x
                        && point[0] <= x + width
                        && point[1] >= y
                        && point[1] <= y + height
                });
                self.gesture
                    .transition(Event::Press, context.target, point, true, Policy::DOCK);
                Some(
                    self.edit
                        .transition(ValueEvent::Begin(context.value), context),
                )
            }
            (UiEventId::Hover, UiEventPhase::Update) if self.edit.dragging => {
                if point != self.press_point {
                    self.hold_value = false;
                }
                self.gesture
                    .transition(Event::Move, context.target, point, true, Policy::DOCK);
                Some(ValueEffect::default())
            }
            (UiEventId::Press, UiEventPhase::End) if pointer.button == UiPointerButton::Primary => {
                self.clicked = self.gesture.transition(
                    Event::Release,
                    context.target,
                    point,
                    true,
                    Policy::DOCK,
                ) == Effect::Click;
                if !self.clicked {
                    self.last_click = None;
                }
                self.cancelled = false;
                Some(self.edit.transition(ValueEvent::Release, context))
            }
            (UiEventId::Click, UiEventPhase::End) if self.clicked => {
                self.clicked = false;
                let double = self.last_click.take().is_some_and(|(previous, origin)| {
                    (0.0..=0.5).contains(&(now - previous))
                        && (point[0] - origin[0]).abs() <= 5.0
                        && (point[1] - origin[1]).abs() <= 5.0
                });
                if double {
                    self.draft = acacia_ui_controls::format_display(context.value, 3);
                    self.focus = Some(format!("{}-input", self.id));
                    Some(self.edit.transition(ValueEvent::OpenInput, context))
                } else {
                    self.last_click = Some((now, point));
                    Some(ValueEffect::default())
                }
            }
            _ => None,
        }
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        context: &ValueContext<'_>,
        elements: &Elements,
    ) {
        let value = self.value(context);
        commands.set_binding(
            document,
            UiBindingId::from_name(self.id),
            UiValue::number(value.into()),
        );
        presentation::flag(
            commands,
            document,
            &format!("{}-editing", self.id),
            self.edit.editing,
        );
        presentation::flag(
            commands,
            document,
            &format!("{}-sliding", self.id),
            !self.edit.editing,
        );
        presentation::text(
            commands,
            document,
            &format!("{}-draft", self.id),
            &self.draft,
        );
        self.paint(commands, context, |id| elements.get(id));
    }

    pub fn value(&self, context: &ValueContext<'_>) -> f32 {
        if self.edit.dragging {
            self.edit.preview
        } else {
            context.value
        }
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub fn editing(&self) -> bool {
        self.edit.editing
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub fn draft(&self) -> &str {
        &self.draft
    }

    pub fn paint(
        &mut self,
        commands: &mut UiPresentationCommands,
        context: &ValueContext<'_>,
        element: impl Fn(&str) -> Option<UiElementId>,
    ) {
        if let Some((element, value)) = self.restore.take() {
            commands.set_number(element, value.into());
        }
        if let Some(window) = self.blur.take() {
            commands.clear_focus(window);
        }
        paint_value(commands, self.id, self.value(context), context, &element);
        if let Some(element) = self.focus.as_ref().and_then(|id| element(id)) {
            commands.focus(element);
            self.focus = None;
        }
    }
}

pub fn paint_value(
    commands: &mut UiPresentationCommands,
    id: &str,
    value: f32,
    context: &ValueContext<'_>,
    element: impl Fn(&str) -> Option<UiElementId>,
) {
    let fraction = acacia_ui_controls::fraction_of_value(context.minimum, context.maximum, value);
    for (suffix, property) in [("fill", "width"), ("knob", "left")] {
        if let Some(element) = element(&format!("{id}-{suffix}")) {
            commands.set(
                element,
                acacia_ui::longhand_id(property).unwrap(),
                UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                    UiLengthPercentage::percent(fraction * 100.0),
                )),
            );
        }
    }
}
