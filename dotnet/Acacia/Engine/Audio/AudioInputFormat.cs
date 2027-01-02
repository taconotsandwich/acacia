namespace Acacia.Engine.Audio;

/// <summary>The format of a running capture on both sides of the conversion.</summary>
public readonly record struct AudioInputFormat(
    string DeviceId,
    string DeviceName,
    int DeviceSampleRate,
    int DeviceChannels,
    int CaptureSampleRate,
    int CaptureChannels,
    int SampleRate,
    int Channels,
    AudioStreamBuffering Buffering
);
