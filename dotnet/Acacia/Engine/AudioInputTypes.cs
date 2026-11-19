namespace Acacia.Engine;

public enum AudioInputPermission : byte
{
    Undetermined = 0,
    Pending = 1,
    Granted = 2,
    Denied = 3,
}

/// <summary>How to open the input device.</summary>
public readonly record struct AudioInputOptions
{
    public AudioInputOptions() { }

    /// <summary>The <see cref="AudioDeviceInfo.Id"/> of an input device; null takes the host default.</summary>
    public string? Device { get; init; } = null;
    /// <summary>Channels that <see cref="AudioInputSession.Read"/> delivers; 0 keeps the capture channel count.</summary>
    public ushort Channels { get; init; } = 1;
    /// <summary>Zero-based device channel captured as mono for every reader, recording and monitor; null retains all channels.</summary>
    public ushort? SourceChannel { get; init; } = null;
    /// <summary>Sample rate that <see cref="AudioInputSession.Read"/> delivers; null follows the output clock.</summary>
    public uint? SampleRate { get; init; } = null;
    /// <summary>How much audio the ring holds, at the device rate, before frames drop.</summary>
    public uint LatencyMs { get; init; } = 500;
    /// <summary>Frames per device callback; 0 leaves the choice to the host.</summary>
    public uint BufferSize { get; init; } = 0;
    public AudioInputProcessingOptions Processing { get; init; } = default;
}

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
    AudioStreamBuffering Buffering);

/// <summary>Frames captured and consumed at CaptureSampleRate, and the output clock sample of the last capture.</summary>
public readonly record struct AudioInputPosition(ulong Captured, ulong Consumed, ulong DspSample);

/// <summary>Overflows counts ring overflow blocks and host overrun notifications; OverflowFrames counts known ring drops.</summary>
public readonly record struct AudioInputDiagnostics(
    ulong OverflowFrames,
    ulong Overflows,
    ulong MonitorOverflowFrames,
    ulong MonitorUnderrunFrames);

/// <summary>How to play the microphone back.</summary>
public readonly record struct AudioInputMonitorOptions
{
    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioInputMonitorOptions() { }

    /// <summary>The bus the voice plays on, with its effects and meters.</summary>
    public AudioBusId Bus { get; init; } = AudioBusId.Master;
    public float Volume { get; init; } = 1f;
    public byte Priority { get; init; } = 128;
    public AudioFade FadeIn { get; init; } = AudioFade.Immediate;
    /// <summary>Microphone audio queued before the voice starts; the voice plays that far behind the microphone.</summary>
    public uint LatencyMs { get; init; } = 20;
    /// <summary>Clock correction; null uses a fixed ratio. Buffering may grow to fit the output block and filter.</summary>
    public AudioInputDriftOptions? Drift { get; init; } = new AudioInputDriftOptions();
}

public readonly record struct AudioInputDriftOptions
{
    public AudioInputDriftOptions() { }
    public float MaxCorrectionPpm { get; init; } = 1000f;
    public float ResponseSeconds { get; init; } = 2f;
}

public readonly record struct AudioInputDriftStatus(
    float CorrectionPpm, uint BufferedFrames, uint TargetFrames, bool Limited);

public enum AudioInputProcessingMode : byte
{
    Disabled,
    Preferred,
    Required,
    RequireDisabled,
}

public readonly record struct AudioInputProcessingOptions(
    AudioInputProcessingMode EchoCancellation,
    AudioInputProcessingMode NoiseSuppression,
    AudioInputProcessingMode AutomaticGainControl);

public readonly record struct AudioInputProcessingCapabilities(
    bool EchoCancellation, bool NoiseSuppression, bool AutomaticGainControl);

public enum AudioInputProcessingState : byte
{
    Unknown,
    Disabled,
    Enabled,
}

public readonly record struct AudioInputProcessingStatus(
    AudioInputProcessingState EchoCancellation,
    AudioInputProcessingState NoiseSuppression,
    AudioInputProcessingState AutomaticGainControl);
