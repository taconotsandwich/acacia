namespace Acacia.Engine.Audio;

/// <summary>One read of a voice's monitor: its render state, the DSP sample of that state, and its timeline.</summary>
public readonly record struct AudioVoiceStatus(
    AudioRenderState State,
    ulong DspSample,
    double PositionSeconds,
    double PlayedSeconds,
    bool Sustaining,
    ulong DroppedMarkers
)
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
        AudioGuards.RequireNonNegative(value.PositionSeconds, nameof(value.PositionSeconds));
        AudioGuards.RequireNonNegative(value.PlayedSeconds, nameof(value.PlayedSeconds));
        return new AudioVoiceStatus(
            state,
            value.DspSample,
            value.PositionSeconds,
            value.PlayedSeconds,
            AudioInterop.ReadBool(value.Sustaining, "Audio monitor sustaining state is invalid"),
            value.DroppedMarkers
        );
    }
}
