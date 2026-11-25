use super::*;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(extends = web_sys::Event, js_name = MIDIMessageEvent)]
    type Message;

    #[wasm_bindgen(method, getter, catch, js_name = data)]
    fn bytes(this: &Message) -> Result<js_sys::Uint8Array, JsValue>;
}

pub(super) fn receive(event: &MidiMessageEvent, producer: &mut Producer) -> Result<(), AudioError> {
    // web_sys::MidiMessageEvent::data copies the whole JS payload into a Vec.
    // Borrow its typed array and copy fixed chunks into the bounded decoder.
    let bytes = event.unchecked_ref::<Message>().bytes().map_err(error)?;
    let timestamp = (event.time_stamp().max(0.0) * 1000.0) as u64;
    let mut scratch = [0_u8; 1024];
    let mut offset = 0;
    while offset < bytes.length() {
        let count = (bytes.length() - offset).min(scratch.len() as u32);
        bytes
            .subarray(offset, offset + count)
            .copy_to(&mut scratch[..count as usize]);
        producer.push(timestamp, &scratch[..count as usize]);
        offset += count;
    }
    Ok(())
}

pub(super) struct Receiver {
    pub lease: Rc<port::Lease>,
    pub producer: Producer,
}

impl Receiver {
    pub fn receive(&mut self, event: MidiMessageEvent) {
        if matches!(self.lease.ready(), Ok(true))
            && let Err(error) = receive(&event, &mut self.producer)
        {
            self.lease.fail(&error);
        }
    }
}
