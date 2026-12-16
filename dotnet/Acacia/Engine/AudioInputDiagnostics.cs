namespace Acacia.Engine;

/// <summary>
/// Overflows counts ring overflow blocks and host overrun notifications; OverflowFrames counts known ring drops.
/// </summary>
internal readonly record struct AudioInputDiagnostics(
    ulong OverflowFrames,
    ulong Overflows,
    ulong MonitorOverflowFrames,
    ulong MonitorUnderrunFrames
);
