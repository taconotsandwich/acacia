namespace Acacia.Engine.Audio;

/// <summary>One read of a voice's monitor: its render state and the DSP sample of that state.</summary>
public readonly record struct AudioVoiceStatus(AudioRenderState State, ulong DspSample)
{
    /// <summary>The voice has ended and plays no more.</summary>
    public bool IsTerminal =>
        State
            is AudioRenderState.Finished
                or AudioRenderState.Stopped
                or AudioRenderState.Rejected
                or AudioRenderState.Evicted;

    internal static AudioVoiceStatus FromNative(in FfiAudioVoiceStatus value)
    {
        var state = (AudioRenderState)value.State;
        EnumGuards.ThrowIfUndefined(state, nameof(value.State));
        return new AudioVoiceStatus(state, value.DspSample);
    }
}
