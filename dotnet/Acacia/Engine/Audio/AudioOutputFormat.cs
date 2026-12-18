namespace Acacia.Engine.Audio;

/// <summary>
/// The device an open output runs on and the format it delivers; <see cref="DeviceId"/> is empty when the host reports
/// none.
/// </summary>
public readonly record struct AudioOutputFormat(
    string DeviceId,
    AudioBackend Backend,
    string DeviceName,
    uint SampleRate,
    ushort Channels,
    AudioStreamBuffering Buffering
);
