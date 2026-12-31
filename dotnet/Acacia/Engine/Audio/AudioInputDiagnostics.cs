namespace Acacia.Engine.Audio;

/// <summary>What a capture and its monitor voice lost since the capture started.</summary>
/// <param name="OverflowFrames">Frames dropped because the ring was full.</param>
/// <param name="Overflows">
/// Ring overflow blocks plus host overrun notifications. The host may report an overrun without a frame count; those do
/// not add <paramref name="OverflowFrames"/>.
/// </param>
/// <param name="MonitorOverflowFrames">Frames the monitor voice had no room to queue.</param>
/// <param name="MonitorUnderrunFrames">
/// Frames the mixer needed for the monitor voice before the microphone delivered them.
/// </param>
public readonly record struct AudioInputDiagnostics(
    ulong OverflowFrames,
    ulong Overflows,
    ulong MonitorOverflowFrames,
    ulong MonitorUnderrunFrames
);
