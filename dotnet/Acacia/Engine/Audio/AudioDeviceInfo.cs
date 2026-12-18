namespace Acacia.Engine.Audio;

/// <summary>
/// One entry of the device list. <see cref="Channels"/> and <see cref="SampleRate"/> are null when the host does not
/// report them.
/// </summary>
public readonly record struct AudioDeviceInfo(
    string Id,
    AudioBackend Backend,
    string Name,
    AudioDeviceKind Kind,
    bool IsDefault,
    ushort? Channels,
    uint? SampleRate
);
