use super::super::fake::{F32, F64, I16, Model, Rig, UNSETTLED, config, play};
use super::*;

#[test]
fn a_device_offers_every_rate_and_channel_count_of_its_driver() {
    let model = Model {
        inputs: vec![I16],
        ..Model::new("A", F64)
    };
    let rig = Rig::new(UNSETTLED, [model]);
    let device = rig.device("A");
    let buffer = SupportedBufferSize::Range { min: 128, max: 512 };
    let ranges = |channels: &[u16], format| {
        let ranges = [44_100, 48_000].into_iter().flat_map(|rate| {
            channels
                .iter()
                .map(move |channels| SupportedStreamConfigRange::new(*channels, rate, rate, buffer, format))
        });
        ranges.collect::<Vec<_>>()
    };
    let outputs: Vec<_> = device.supported_output_configs().unwrap().collect();
    assert_eq!(outputs, ranges(&[1, 2], SampleFormat::F64));
    let inputs: Vec<_> = device.supported_input_configs().unwrap().collect();
    assert_eq!(inputs, ranges(&[1], SampleFormat::I16));
    let default = SupportedStreamConfig::new(2, 48_000, buffer, SampleFormat::F64);
    assert_eq!(device.default_output_config(), Ok(default));
}

#[test]
fn a_running_device_offers_what_its_streams_share() {
    let rig = Rig::new(UNSETTLED, [Model::new("A", F32), Model::new("B", F32)]);
    let (device, idle) = (rig.device("A"), rig.device("B"));
    let running = config(1, 44_100, cpal::BufferSize::Fixed(384));
    let stream = play(&device, running, 0.0_f32).unwrap();
    let buffer = SupportedBufferSize::Range { min: 384, max: 384 };
    let shared = SupportedStreamConfig::new(2, 44_100, buffer, SampleFormat::F32);
    assert_eq!(device.default_input_config(), Ok(shared));
    assert_eq!(device.default_output_config(), Ok(shared));
    for config in device.supported_input_configs().unwrap() {
        assert_eq!((config.min_sample_rate(), config.max_sample_rate()), (44_100, 44_100));
        assert_eq!(*config.buffer_size(), buffer);
    }
    assert_eq!(idle.default_output_config().unwrap().sample_rate(), 48_000);
    drop(stream);
    assert_eq!(device.supported_output_configs().unwrap().count(), 4);
}

#[test]
fn devices_are_named_by_their_driver() {
    let output = Model {
        inputs: Vec::new(),
        ..Model::new("Outputs", F32)
    };
    let input = Model {
        outputs: Vec::new(),
        ..Model::new("Inputs", F32)
    };
    let models = [Model::new("Both", F32), output, input];
    let rig = Rig::new(UNSETTLED, models);
    for (name, direction) in [
        ("Both", DeviceDirection::Duplex),
        ("Outputs", DeviceDirection::Output),
        ("Inputs", DeviceDirection::Input),
    ] {
        let device = rig.device(name);
        assert_eq!(device.id().unwrap().id(), name);
        assert_eq!(rig.host().device_by_id(&device.id().unwrap()), Some(device.clone()));
        let description = device.description().unwrap();
        assert_eq!((description.name(), description.direction()), (name, direction));
        assert_eq!(description.driver(), Some(name));
    }
    let inputs = rig.device("Inputs");
    assert!(inputs.supports_input() && !inputs.supports_output());
    let error = inputs.default_output_config().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UnsupportedOperation);
}

#[cfg(feature = "asio")]
#[test]
fn cpal_carries_the_host_as_its_own() {
    use super::super::fake::STEREO;
    let rig = Rig::new(UNSETTLED, [Model::new("A", F32), Model::new("B", F64)]);
    let host = Host::new(rig.registry.clone(), HostId::Custom);
    let host: cpal::Host = cpal::platform::CustomHost::from_host(host).into();
    let id = DeviceId::new(HostId::Custom, "B");
    let device = host.device_by_id(&id).unwrap();
    assert_eq!(device.id(), Ok(id));
    let stream = device
        .build_output_stream(STEREO, |data: &mut [f64], _: &_| data.fill(0.5), |_| {}, None)
        .unwrap();
    stream.play().unwrap();
    rig.switch(0);
    assert_eq!(rig.played(1, 0), 0.5_f64.to_le_bytes());
    assert_eq!(host.default_output_device().unwrap().id(), device.id());
    assert_eq!(stream.buffer_size(), Ok(256));
}
