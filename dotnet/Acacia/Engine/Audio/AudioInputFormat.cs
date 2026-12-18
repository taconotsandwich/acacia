namespace Acacia.Engine.Audio;

/// <summary>The format of a running capture on both sides of the conversion.</summary>
public readonly record struct AudioInputFormat(
    string DeviceId,
    string DeviceName,
    uint DeviceSampleRate,
    ushort DeviceChannels,
    uint CaptureSampleRate,
    ushort CaptureChannels,
    uint SampleRate,
    ushort Channels,
    AudioStreamBuffering Buffering
);
