namespace Acacia.Engine.Audio;

/// <summary>How to open the input device.</summary>
public readonly record struct AudioInputOptions
{
    private readonly ushort? _channels;
    private readonly uint? _latencyMs;

    /// <summary>The <see cref="AudioDeviceInfo.Id"/> of an input device; null takes the host default.</summary>
    public string? Device { get; init; }

    /// <summary>
    /// Channels that <see cref="AudioInputSession.Read"/> delivers; 0 keeps the capture channel count.
    /// </summary>
    public ushort Channels
    {
        get => _channels ?? 1;
        init => _channels = AudioUnset.Store<ushort>(value, 1);
    }

    /// <summary>
    /// Zero-based device channel captured as mono for every reader, recording and monitor; null retains all channels.
    /// </summary>
    public ushort? SourceChannel { get; init; }

    /// <summary>
    /// Sample rate that <see cref="AudioInputSession.Read"/> delivers; null follows the output clock.
    /// </summary>
    public uint? SampleRate { get; init; }

    /// <summary>How much audio the ring holds, at the device rate, before frames drop.</summary>
    public uint LatencyMs
    {
        get => _latencyMs ?? 500;
        init => _latencyMs = AudioUnset.Store<uint>(value, 500);
    }

    /// <summary>Frames per device callback; 0 leaves the choice to the host.</summary>
    public uint BufferSize { get; init; }
    public AudioInputProcessingOptions Processing { get; init; }
}
