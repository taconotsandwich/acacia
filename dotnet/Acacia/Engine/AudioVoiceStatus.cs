using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal readonly record struct AudioVoiceStatus(
    AudioRenderState State,
    ulong DspSample,
    double PositionSeconds,
    double PlayedSeconds,
    bool Sustaining,
    ulong DroppedMarkers
)
{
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
