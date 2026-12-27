namespace Acacia.Engine.Window;

/// <summary>
/// Raised when the monitor list changes: the first time the platform reports it, and whenever a monitor is plugged
/// in, pulled or changes its mode. <see cref="Generation"/> is the new <see cref="Monitors.Generation"/>.
/// </summary>
public readonly record struct MonitorsChangedEvent(ulong Generation);
