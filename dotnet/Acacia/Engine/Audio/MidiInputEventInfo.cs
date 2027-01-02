namespace Acacia.Engine.Audio;

/// <summary>TimestampMicros has a backend-specific epoch. DspSample is observed
/// when the complete message arrives, at render-block resolution.</summary>
public readonly record struct MidiInputEventInfo(
    ulong TimestampMicros,
    ulong DspSample,
    int ByteCount,
    bool ClockPaused
)
{
    internal static MidiInputEventInfo FromNative(FfiMidiInputInfo value) =>
        new(value.TimestampMicros, value.DspSample, (int)value.ByteCount, value.ClockPaused != 0);
}
