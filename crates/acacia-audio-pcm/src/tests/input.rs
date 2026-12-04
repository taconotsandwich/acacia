use super::*;
use crate::{AudioPcmOptions, AudioPcmSubscription, subscribe};

fn reader(control: &mut Control) -> Result<AudioPcmSubscription, AudioError> {
    control.attach(|format, clock| subscribe(format, clock, AudioPcmOptions::default(), None))
}

#[test]
fn finishing_the_source_ends_its_readers_and_refuses_new_ones() {
    let format = AudioPcmFormat {
        sample_rate: 1000,
        channels: 1,
    };
    let (mut control, _writer) = channel(format, Arc::new(DspClock::new(1000)), None).unwrap();
    let subscription = reader(&mut control).unwrap();
    assert!(!subscription.status().finished);
    control.finish();
    assert!(subscription.status().finished);
    assert!(reader(&mut control).is_err());
}
