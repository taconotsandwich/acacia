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
    void SetParameter(int index, AudioEffectParameterValueView value);
}

public interface IAudioSpatializer : IAudioProcessor
{
    /// <summary>Angles are in radians. Latency must remain constant across directions.</summary>
    void SetDirection(float azimuth, float elevation);
}

public enum AudioEffectParameterValueViewKind { Float, Integer, Boolean, Data }

public readonly ref struct AudioEffectParameterValueView
{
    private readonly FfiAudioEffectParameterValueView _value;
    private readonly ReadOnlySpan<byte> _data;

    internal unsafe AudioEffectParameterValueView(in FfiAudioEffectParameterValueView value)
    {
        if (value.Kind > 3 || value.DataLen > 65_536 || (value.Kind == 3 && value.DataLen != 0 && value.Data == IntPtr.Zero))
            throw new ArgumentException("Invalid native processor parameter value.");
        _value = value;
        _data = value.Kind == 3 ? new ReadOnlySpan<byte>((void*)value.Data, checked((int)value.DataLen)) : default;
    }

    public AudioEffectParameterValueViewKind Kind => (AudioEffectParameterValueViewKind)_value.Kind;
    public float Float => Kind == AudioEffectParameterValueViewKind.Float ? _value.FloatValue : throw WrongKind();
    public int Integer => Kind == AudioEffectParameterValueViewKind.Integer ? _value.IntValue : throw WrongKind();
    public bool Boolean => Kind == AudioEffectParameterValueViewKind.Boolean
        ? _value.BoolValue != 0 : throw WrongKind();
    public ReadOnlySpan<byte> Data => Kind == AudioEffectParameterValueViewKind.Data ? _data : throw WrongKind();
    private static InvalidOperationException WrongKind() => new("The processor parameter has a different value type.");
}
