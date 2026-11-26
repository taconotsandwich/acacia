// -----------------------------------------------------------------------
// Presenting from a thread without the world: recorded writes, forwarded
// facts and actions
// -----------------------------------------------------------------------

/// One canonical command batch, as a managed caller writes one.
pub(crate) fn batch(
    write: impl FnOnce(&mut acacia_ui_api::UiMessageWriter) -> Vec<acacia_ui_api::UiPresentationCommandData>,
) -> Vec<u8> {
    let mut writer =
        acacia_ui_api::UiMessageWriter::new(acacia_ui_api::UiMessageRootKind::PresentationCommands);
    let commands: Vec<_> = write(&mut writer)
        .into_iter()
        .map(acacia_ui_api::UiPresentationCommand::new)
        .collect();
    let commands = writer.push_list(&commands).unwrap();
    writer
        .finish(&acacia_ui_api::UiPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

/// The command writing `text` as `element`'s text.
pub(crate) fn write_text(
    command: u64,
    element: UiElementId,
    text: acacia_ui_api::UiStringRef,
) -> acacia_ui_api::UiPresentationCommandData {
    acacia_ui_api::UiPresentationCommandData::TrySet(acacia_ui_api::UiCommandTargetValue {
        command: UiCommandId::new(command),
        element,
        property: acacia_ui_api::UiPropertyId::TEXT,
        value: acacia_ui_api::UiPropertyValue::new(acacia_ui_api::UiPropertyValueData::String(
            text,
        )),
    })
}

pub(crate) fn set_text(element: UiElementId, text: &str) -> Vec<u8> {
    batch(|writer| {
        vec![write_text(3, element, writer.push_str(text).unwrap())]
    })
}

#[test]
fn a_binding_restores_whatever_was_bound_before() {
    assert!(UiPresentationProxy::bound().is_none());
    let write = set_text(UiElementId::NONE, "recorded");
    let execute_bound = || {
        UiPresentationProxy::bound()
            .expect("a proxy is bound")
            .execute(&write)
            .unwrap();
    };
    let outer = UiPresentationProxy::default();
    let inner = UiPresentationProxy::default();
    let outer_binding = outer.bind();
    {
        let _inner_binding = inner.bind();
        execute_bound();
    }
    execute_bound();
    assert_eq!(inner.take_recorded().len(), 1);
    assert_eq!(outer.take_recorded().len(), 1);
    drop(outer_binding);
    assert!(UiPresentationProxy::bound().is_none());
}
