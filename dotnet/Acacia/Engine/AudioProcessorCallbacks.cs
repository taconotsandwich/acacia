namespace Acacia.Engine;

public readonly record struct AudioProcessorFormat(int MaxFrames, int Channels, int SampleRate);

/// <summary>One instance per voice or effect slot. Processing, reset, and frame queries
/// run on the audio thread: avoid allocation, blocking, and calls into engine APIs.
/// Disposal runs after native reclamation, outside the audio thread.</summary>
public interface IAudioProcessor : IDisposable
{
    void Process(Span<float> interleaved, int frames);
    void Reset();
    ulong LatencyFrames { get; }
    ulong TailFrames { get; }
}

public interface IAudioEffectProcessor : IAudioProcessor
{
    /// <summary>Data is borrowed for this call only. Defaults are applied before processing.</summary>
    void SetParameter(int index, AudioProcessorValue value);
}

public interface IAudioSpatializer : IAudioProcessor
{
    /// <summary>Angles are in radians. Latency must remain constant across directions.</summary>
    void SetDirection(float azimuth, float elevation);
}

public enum AudioProcessorValueKind { Float, Integer, Boolean, Data }

public readonly ref struct AudioProcessorValue
{
    private readonly FfiAudioProcessorValue _value;
    private readonly ReadOnlySpan<byte> _data;

    internal unsafe AudioProcessorValue(in FfiAudioProcessorValue value)
    {
        if (value.Kind > 3 || value.DataLen > 65_536 || (value.Kind == 3 && value.DataLen != 0 && value.Data == IntPtr.Zero))
            throw new ArgumentException("Invalid native processor parameter value.");
        _value = value;
        _data = value.Kind == 3 ? new ReadOnlySpan<byte>((void*)value.Data, checked((int)value.DataLen)) : default;
    }

    public AudioProcessorValueKind Kind => (AudioProcessorValueKind)_value.Kind;
    public float Float => Kind == AudioProcessorValueKind.Float ? _value.FloatValue : throw WrongKind();
    public int Integer => Kind == AudioProcessorValueKind.Integer ? _value.IntValue : throw WrongKind();
    public bool Boolean => Kind == AudioProcessorValueKind.Boolean ? _value.BoolValue != 0 : throw WrongKind();
    public ReadOnlySpan<byte> Data => Kind == AudioProcessorValueKind.Data ? _data : throw WrongKind();
    private static InvalidOperationException WrongKind() => new("The processor parameter has a different value type.");
}
