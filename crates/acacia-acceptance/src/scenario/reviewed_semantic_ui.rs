mod oracle;

use std::collections::BTreeSet;

use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
};
pub(in crate::scenario) use oracle::{
    Rect, SemanticNode, activation_recipient, focus_recipient, physical_recipient,
};

pub(in crate::scenario) const Z_ORDER_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; position: relative; }
#high { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 10; }
#low { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 0; }
</style></head><body><button id="high"></button><button id="low"></button></body></html>"#;

pub(in crate::scenario) const DISABLED_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#disabled { position: absolute; left: 0; top: 0; width: 80px; height: 80px; }
#enabled { position: absolute; left: 100px; top: 0; width: 80px; height: 80px; }
</style></head><body><input id="disabled" disabled="true"></input><button id="enabled"></button></body></html>"#;

pub(in crate::scenario) const FOCUS_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#first { position: absolute; left: 0; top: 0; width: 80px; height: 30px; }
#second { position: absolute; left: 0; top: 40px; width: 80px; height: 30px; }
</style></head><body><input id="first"></input><input id="second"></input></body></html>"#;

pub(in crate::scenario) const CLIPPING_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#background { position: absolute; left: 0; top: 0; width: 200px; height: 100px; z-index: 0; }
#clip { position: absolute; left: 0; top: 0; width: 40px; height: 40px; overflow: hidden; z-index: 1; }
#outside { position: absolute; left: 30px; top: 0; width: 40px; height: 40px; z-index: 2; }
</style></head><body><button id="background"></button><div id="clip"><button id="outside"></button></div></body></html>"#;

const DISPATCH_CASE_MAP: &str = "ancestor-clipping=>background activation count 1; z-order=>high activation count 1; disabled-state=>enabled peer activation count 1; focus-routing=>first text A and second text B";
const INELIGIBLE_CASE_MAP: &str = "ancestor-clipping=>overflowing child activation count 0; z-order=>low activation count 0; disabled-state=>disabled activation and focus counts 0; focus-routing=>cross-routed text count 0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SemanticUiCase {
    AncestorClipping,
    ZOrder,
    DisabledState,
    FocusRouting,
}

impl SemanticUiCase {
    fn parse(world: &AcceptanceWorld) -> Result<Self, String> {
        if world.scope.plan().scenario_id().as_str() != "runtime-ui-semantic-hit-testing-001" {
            return Err(format!(
                "reviewed semantic UI binding does not own scenario `{}`",
                world.scope.plan().scenario_id()
            ));
        }
        let case_id = world
            .scope
            .plan()
            .execution_id()
            .case_id()
            .ok_or_else(|| "reviewed semantic UI Outline has no case identity".to_owned())?
            .as_str();
        match case_id {
            "ancestor-clipping" => Ok(Self::AncestorClipping),
            "z-order" => Ok(Self::ZOrder),
            "disabled-state" => Ok(Self::DisabledState),
            "focus-routing" => Ok(Self::FocusRouting),
            other => Err(format!(
                "reviewed semantic UI binding does not own case `{other}`"
            )),
        }
    }

    const fn setup(self) -> ReviewedSemanticUiSetup {
        match self {
            Self::AncestorClipping => ReviewedSemanticUiSetup::AncestorClipping,
            Self::ZOrder => ReviewedSemanticUiSetup::ZOrder,
            Self::DisabledState => ReviewedSemanticUiSetup::DisabledState,
            Self::FocusRouting => ReviewedSemanticUiSetup::FocusRouting,
        }
    }

    const fn input(self) -> ReviewedSemanticUiInput {
        match self {
            Self::AncestorClipping => ReviewedSemanticUiInput::ClickClippedOverflow,
            Self::ZOrder => ReviewedSemanticUiInput::ClickOverlap,
            Self::DisabledState => ReviewedSemanticUiInput::ClickDisabledThenEnabled,
            Self::FocusRouting => ReviewedSemanticUiInput::TypeIntoFirstThenSecond,
        }
    }

    const fn dispatch(self) -> ReviewedSemanticUiDispatch {
        match self {
            Self::AncestorClipping => ReviewedSemanticUiDispatch::BackgroundActivated,
            Self::ZOrder => ReviewedSemanticUiDispatch::HighActivated,
            Self::DisabledState => ReviewedSemanticUiDispatch::EnabledPeerActivated,
            Self::FocusRouting => ReviewedSemanticUiDispatch::IndependentText,
        }
    }

    const fn exclusion(self) -> ReviewedSemanticUiExclusion {
        match self {
            Self::AncestorClipping => ReviewedSemanticUiExclusion::OverflowingChildInactive,
            Self::ZOrder => ReviewedSemanticUiExclusion::LowInactive,
            Self::DisabledState => ReviewedSemanticUiExclusion::DisabledInactiveAndUnfocused,
            Self::FocusRouting => ReviewedSemanticUiExclusion::NoCrossRoutedText,
        }
    }

    const fn document(self) -> (&'static str, u32, u32) {
        match self {
            Self::AncestorClipping => (CLIPPING_DOCUMENT, 200, 100),
            Self::ZOrder => (Z_ORDER_DOCUMENT, 200, 200),
            Self::DisabledState => (DISABLED_DOCUMENT, 200, 100),
            Self::FocusRouting => (FOCUS_DOCUMENT, 200, 100),
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::AncestorClipping => "ancestor-clipping",
            Self::ZOrder => "z-order",
            Self::DisabledState => "disabled-state",
            Self::FocusRouting => "focus-routing",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedSemanticUiSetup {
    AncestorClipping,
    ZOrder,
    DisabledState,
    FocusRouting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedSemanticUiInput {
    ClickClippedOverflow,
    ClickOverlap,
    ClickDisabledThenEnabled,
    TypeIntoFirstThenSecond,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedSemanticUiDispatch {
    BackgroundActivated,
    HighActivated,
    EnabledPeerActivated,
    IndependentText,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedSemanticUiExclusion {
    OverflowingChildInactive,
    LowInactive,
    DisabledInactiveAndUnfocused,
    NoCrossRoutedText,
}

#[derive(Debug)]
enum SemanticUiResult {
    AncestorClipping {
        background: u32,
        overflowing: u32,
        hit: Option<u32>,
        recipients: Vec<u32>,
    },
    ZOrder {
        high: u32,
        low: u32,
        hit: Option<u32>,
        recipients: Vec<u32>,
    },
    DisabledState {
        disabled: u32,
        enabled: u32,
        disabled_recipients: Vec<u32>,
        disabled_focus: Option<u32>,
        enabled_recipients: Vec<u32>,
    },
    FocusRouting {
        first: u32,
        second: u32,
        first_focus: Option<u32>,
        second_focus: Option<u32>,
        first_text: Option<String>,
        second_text: Option<String>,
    },
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedSemanticUiDriver {
    case: Option<SemanticUiCase>,
    prepared: bool,
    result: Option<SemanticUiResult>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_semantic_ui(
        &mut self,
        setup: ReviewedSemanticUiSetup,
    ) -> Result<(), String> {
        if self.reviewed_semantic_ui.prepared {
            return Err("reviewed semantic UI Given executed more than once".to_owned());
        }
        let case = SemanticUiCase::parse(self)?;
        if setup != case.setup() {
            return Err(format!(
                "semantic UI case `{}` received setup {setup:?}; expected {:?}",
                case.label(),
                case.setup()
            ));
        }
        qualify_independent_setup(case)?;
        self.scope.install_constructed_workspace()?;
        let (document, width, height) = case.document();
        self.scope
            .semantic_ui()?
            .mount_document(document, width, height)?;
        let canvas = self.scope.semantic_ui()?.canvas()?;
        validate_case_selectors(&canvas, case)?;
        drop(canvas);
        self.reviewed_semantic_ui.case = Some(case);
        self.reviewed_semantic_ui.prepared = true;
        Ok(())
    }

    pub fn execute_reviewed_semantic_ui(
        &mut self,
        input: ReviewedSemanticUiInput,
    ) -> Result<(), String> {
        let case = self
            .reviewed_semantic_ui
            .case
            .ok_or_else(|| "reviewed semantic UI When ran before Given".to_owned())?;
        if input != case.input() {
            return Err(format!(
                "semantic UI case `{}` received input {input:?}; expected {:?}",
                case.label(),
                case.input()
            ));
        }
        if self.reviewed_semantic_ui.result.is_some() {
            return Err("reviewed semantic UI When executed more than once".to_owned());
        }
        let mut canvas = self.scope.semantic_ui()?.canvas_mut()?;
        let result = match case {
            SemanticUiCase::AncestorClipping => {
                let background = canvas.node("#background")?;
                let overflowing = canvas.node("#outside")?;
                let point = [60.0, 10.0];
                let hit = canvas.hit(point)?;
                canvas.click(point)?;
                SemanticUiResult::AncestorClipping {
                    background,
                    overflowing,
                    hit,
                    recipients: canvas.click_recipients()?,
                }
            }
            SemanticUiCase::ZOrder => {
                let high = canvas.node("#high")?;
                let low = canvas.node("#low")?;
                let point = [10.0, 10.0];
                let hit = canvas.hit(point)?;
                canvas.click(point)?;
                SemanticUiResult::ZOrder {
                    high,
                    low,
                    hit,
                    recipients: canvas.click_recipients()?,
                }
            }
            SemanticUiCase::DisabledState => {
                let disabled = canvas.node("#disabled")?;
                let enabled = canvas.node("#enabled")?;
                canvas.click([10.0, 10.0])?;
                let disabled_recipients = canvas.click_recipients()?;
                let disabled_focus = canvas.focused_node()?;
                canvas.clear_events()?;
                canvas.click([110.0, 10.0])?;
                SemanticUiResult::DisabledState {
                    disabled,
                    enabled,
                    disabled_recipients,
                    disabled_focus,
                    enabled_recipients: canvas.click_recipients()?,
                }
            }
            SemanticUiCase::FocusRouting => {
                let first = canvas.node("#first")?;
                let second = canvas.node("#second")?;
                canvas.click([10.0, 10.0])?;
                let first_focus = canvas.focused_node()?;
                canvas.type_text([10.0, 10.0], "A")?;
                canvas.click([10.0, 50.0])?;
                let second_focus = canvas.focused_node()?;
                canvas.type_text([10.0, 50.0], "B")?;
                SemanticUiResult::FocusRouting {
                    first,
                    second,
                    first_focus,
                    second_focus,
                    first_text: canvas.node_text(first)?,
                    second_text: canvas.node_text(second)?,
                }
            }
        };
        drop(canvas);
        self.reviewed_semantic_ui.result = Some(result);
        Ok(())
    }

    pub fn record_reviewed_semantic_ui_dispatch(
        &mut self,
        dispatch: ReviewedSemanticUiDispatch,
    ) -> Result<(), String> {
        let case = self
            .reviewed_semantic_ui
            .case
            .ok_or_else(|| "reviewed semantic UI Then ran before Given".to_owned())?;
        if dispatch != case.dispatch() {
            return Err(format!(
                "semantic UI case `{}` received dispatch {dispatch:?}; expected {:?}",
                case.label(),
                case.dispatch()
            ));
        }
        let result = self
            .reviewed_semantic_ui
            .result
            .as_ref()
            .ok_or_else(|| "reviewed semantic UI Then ran before When".to_owned())?;
        let value = if dispatch_matches(result) {
            DISPATCH_CASE_MAP.to_owned()
        } else {
            format!("{}=>observed {result:?}", case.label())
        };
        self.record_semantic_ui_observation("dispatch.case-map", value)
    }

    pub fn record_reviewed_semantic_ui_exclusion(
        &mut self,
        exclusion: ReviewedSemanticUiExclusion,
    ) -> Result<(), String> {
        let case = self
            .reviewed_semantic_ui
            .case
            .ok_or_else(|| "reviewed semantic UI Then ran before Given".to_owned())?;
        if exclusion != case.exclusion() {
            return Err(format!(
                "semantic UI case `{}` received exclusion {exclusion:?}; expected {:?}",
                case.label(),
                case.exclusion()
            ));
        }
        let result = self
            .reviewed_semantic_ui
            .result
            .as_ref()
            .ok_or_else(|| "reviewed semantic UI Then ran before When".to_owned())?;
        let value = if exclusion_matches(result) {
            INELIGIBLE_CASE_MAP.to_owned()
        } else {
            format!("{}=>observed {result:?}", case.label())
        };
        self.record_semantic_ui_observation("ineligible.case-map", value)
    }

    fn record_semantic_ui_observation(
        &mut self,
        id: &'static str,
        value: String,
    ) -> Result<(), String> {
        if !self.reviewed_semantic_ui.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed semantic UI observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            ObservationUnit::Unitless,
            ObservationValue::Text(value),
        ))
    }
}

fn validate_case_selectors(
    canvas: &crate::HeadlessCanvas,
    case: SemanticUiCase,
) -> Result<(), String> {
    let selectors: &[&str] = match case {
        SemanticUiCase::AncestorClipping => &["#background", "#outside"],
        SemanticUiCase::ZOrder => &["#high", "#low"],
        SemanticUiCase::DisabledState => &["#disabled", "#enabled"],
        SemanticUiCase::FocusRouting => &["#first", "#second"],
    };
    for selector in selectors {
        canvas.node(selector)?;
    }
    Ok(())
}

fn qualify_independent_setup(case: SemanticUiCase) -> Result<(), String> {
    match case {
        SemanticUiCase::AncestorClipping => {
            let clip = rect(0.0, 0.0, 40.0, 40.0);
            let nodes = [
                node(
                    "background",
                    rect(0.0, 0.0, 200.0, 100.0),
                    0,
                    true,
                    false,
                    None,
                ),
                node(
                    "overflowing-child",
                    rect(30.0, 0.0, 40.0, 40.0),
                    2,
                    true,
                    false,
                    Some(clip),
                ),
            ];
            require_oracle(
                physical_recipient(&nodes, [60.0, 10.0]),
                Some("background"),
                case,
            )
        }
        SemanticUiCase::ZOrder => {
            let nodes = [
                node("high", rect(0.0, 0.0, 80.0, 80.0), 10, true, false, None),
                node("low", rect(0.0, 0.0, 80.0, 80.0), 0, true, false, None),
            ];
            require_oracle(
                activation_recipient(&nodes, [10.0, 10.0]),
                Some("high"),
                case,
            )
        }
        SemanticUiCase::DisabledState => {
            let nodes = [
                node("disabled", rect(0.0, 0.0, 80.0, 80.0), 0, false, true, None),
                node(
                    "enabled",
                    rect(100.0, 0.0, 80.0, 80.0),
                    0,
                    true,
                    false,
                    None,
                ),
            ];
            if activation_recipient(&nodes, [10.0, 10.0]).is_some()
                || focus_recipient(&nodes, [10.0, 10.0]).is_some()
            {
                return Err(
                    "independent disabled-state oracle admitted disabled control".to_owned(),
                );
            }
            require_oracle(
                activation_recipient(&nodes, [110.0, 10.0]),
                Some("enabled"),
                case,
            )
        }
        SemanticUiCase::FocusRouting => {
            let nodes = [
                node("first", rect(0.0, 0.0, 80.0, 30.0), 0, true, true, None),
                node("second", rect(0.0, 40.0, 80.0, 30.0), 0, true, true, None),
            ];
            require_oracle(focus_recipient(&nodes, [10.0, 10.0]), Some("first"), case)?;
            require_oracle(focus_recipient(&nodes, [10.0, 50.0]), Some("second"), case)
        }
    }
}

fn require_oracle(
    actual: Option<&str>,
    expected: Option<&str>,
    case: SemanticUiCase,
) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "independent semantic UI oracle for `{}` returned {actual:?}; expected {expected:?}",
            case.label()
        ))
    }
}

pub(in crate::scenario) const fn rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect {
        left,
        top,
        width,
        height,
    }
}

pub(in crate::scenario) const fn node(
    id: &'static str,
    rect: Rect,
    z_index: i32,
    enabled: bool,
    focusable: bool,
    ancestor_clip: Option<Rect>,
) -> SemanticNode<'static> {
    SemanticNode {
        id,
        rect,
        z_index,
        enabled,
        focusable,
        ancestor_clip,
    }
}

fn dispatch_matches(result: &SemanticUiResult) -> bool {
    match result {
        SemanticUiResult::AncestorClipping {
            background,
            hit,
            recipients,
            ..
        } => *hit == Some(*background) && recipients.as_slice() == [*background],
        SemanticUiResult::ZOrder {
            high,
            hit,
            recipients,
            ..
        } => *hit == Some(*high) && recipients.as_slice() == [*high],
        SemanticUiResult::DisabledState {
            enabled,
            enabled_recipients,
            ..
        } => enabled_recipients.as_slice() == [*enabled],
        SemanticUiResult::FocusRouting {
            first,
            second,
            first_focus,
            second_focus,
            first_text,
            second_text,
        } => {
            *first_focus == Some(*first)
                && *second_focus == Some(*second)
                && first_text.as_deref() == Some("A")
                && second_text.as_deref() == Some("B")
        }
    }
}

fn exclusion_matches(result: &SemanticUiResult) -> bool {
    match result {
        SemanticUiResult::AncestorClipping {
            overflowing,
            hit,
            recipients,
            ..
        } => *hit != Some(*overflowing) && !recipients.contains(overflowing),
        SemanticUiResult::ZOrder {
            low,
            hit,
            recipients,
            ..
        } => *hit != Some(*low) && !recipients.contains(low),
        SemanticUiResult::DisabledState {
            disabled,
            disabled_recipients,
            disabled_focus,
            ..
        } => !disabled_recipients.contains(disabled) && *disabled_focus != Some(*disabled),
        SemanticUiResult::FocusRouting {
            first_text,
            second_text,
            ..
        } => first_text.as_deref() == Some("A") && second_text.as_deref() == Some("B"),
    }
}
