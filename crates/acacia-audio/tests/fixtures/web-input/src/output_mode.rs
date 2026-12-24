use super::*;

#[wasm_bindgen]
pub fn input_suspended() -> bool {
    SESSION.with_borrow(|slot| {
        slot.as_ref()
            .and_then(|session| session.input.as_ref())
            .is_some_and(AudioInputSession::is_suspended)
    })
}

#[wasm_bindgen]
pub fn output_mode() -> i32 {
    SESSION.with_borrow(|slot| {
        slot.as_ref()
            .and_then(|session| {
                let audio = session.app.world.resource::<acacia_audio::Audio>();
                acacia_audio::engine::AudioState::of(&audio).output_mode()
            })
            .map_or(-1, |mode| mode as i32)
    })
}

#[wasm_bindgen]
pub fn output_mode_pending() -> bool {
    SESSION.with_borrow(|slot| {
        slot.as_ref().is_some_and(|session| {
            acacia_audio::engine::AudioState::of(&session
                .app
                .world.resource::<acacia_audio::Audio>())
                .output_mode_pending()
        })
    })
}

#[wasm_bindgen]
pub fn set_output_mode(mode: u8) -> Result<(), JsValue> {
    let mode = acacia_audio::AudioOutputMode::try_from(mode).map_err(|error| JsValue::from_str(&error.to_string()))?;
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or_else(|| JsValue::from_str("no session"))?;
        acacia_audio::engine::AudioState::of_mut(&mut session.app.world.resource_mut::<acacia_audio::Audio>())
            .set_output_mode(mode)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn render_manual(frames: u32) -> Result<Vec<f32>, JsValue> {
    SESSION.with_borrow(|slot| {
        let session = slot.as_ref().ok_or_else(|| JsValue::from_str("no session"))?;
        acacia_audio::engine::AudioState::of(&session.app.world.resource::<acacia_audio::Audio>())
            .render(frames as usize)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}
