namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    /// <summary>
    /// Crossfade a prepared graph on this voice. Both graphs need resources until the old tail finishes.
    /// </summary>
    public void ReplaceGraph(AudioSourceGraph graph, ulong dspSample = 0, AudioFade fade = default)
    {
        ArgumentNullException.ThrowIfNull(graph);
        AudioGuards.RequireParameter(
            float.IsFinite(fade.Seconds) && fade.Seconds >= 0f,
            "seconds",
            "must be finite and non-negative"
        );
        EnumGuards.ThrowIfUndefined(fade.Shape, nameof(fade));
        StatusCode status = NativeMethods.acacia_audio_graph_replace(
            Id.NativeValue,
            graph.Handle,
            dspSample,
            fade.Seconds,
            (byte)fade.Shape
        );
        GC.KeepAlive(graph);
        AudioInterop.Check(status, "Source graph replacement failed");
    }

    public unsafe AudioGraphReplacementState GraphReplacementState
    {
        get
        {
            uint value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_graph_replacement_state(Id.NativeValue, (IntPtr)(&value)),
                "Source graph replacement state unavailable"
            );
            return (AudioGraphReplacementState)value;
        }
    }

    /// <summary>
    /// Set a typed input at a DSP sample. Overdue values apply on the next rendered sample, including after voice
    /// resume.
    /// </summary>
    public unsafe void SetGraphValue(string name, AudioGraphValue value, ulong dspSample)
    {
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* key = utf8)
        {
            IntPtr data = (IntPtr)key;
            StatusCode status = value.Kind switch
            {
                AudioGraphSignalKind.Float => NativeMethods.acacia_audio_graph_set_float(
                    Id.NativeValue,
                    data,
                    (uint)utf8.Length,
                    value.Float,
                    dspSample
                ),
                AudioGraphSignalKind.Integer => NativeMethods.acacia_audio_graph_set_integer(
                    Id.NativeValue,
                    data,
                    (uint)utf8.Length,
                    value.Integer,
                    dspSample
                ),
                AudioGraphSignalKind.Boolean => NativeMethods.acacia_audio_graph_set_boolean(
                    Id.NativeValue,
                    data,
                    (uint)utf8.Length,
                    (byte)(value.Boolean ? 1 : 0),
                    dspSample
                ),
                _ => throw new ArgumentException("Use TriggerGraph for trigger inputs.", nameof(value)),
            };
            AudioInterop.Check(status, "Graph value change failed");
        }
    }

    /// <summary>Pulse an input at a DSP sample. Same-input pulses on the same rendered sample coalesce.</summary>
    public unsafe void TriggerGraph(string name, ulong dspSample)
    {
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* key = utf8)
            AudioInterop.Check(
                NativeMethods.acacia_audio_graph_trigger(Id.NativeValue, (IntPtr)key, (uint)utf8.Length, dspSample),
                "Graph trigger failed"
            );
    }
}
