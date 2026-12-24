using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Window;

/// <summary>
/// One entry of the monitor list. <see cref="Name"/> is what the platform calls the monitor, made unique in the list,
/// and is what a game saves to find the monitor again. <see cref="Position"/> is the monitor's top-left corner on the
/// desktop in physical pixels, or null where the platform does not say, as on Wayland. <see cref="Width"/> and
/// <see cref="Height"/> are its size in physical pixels in the mode it is in. <see cref="RefreshRateMillihertz"/> is
/// null when the platform does not report one. <see cref="VideoModes"/> are the modes a window can hold the monitor
/// in, smallest first, and are empty where the platform has no exclusive fullscreen: Wayland, the web and the mobile
/// platforms.
/// </summary>
public readonly record struct MonitorInfo(
    string Name,
    Vector2Int? Position,
    int Width,
    int Height,
    double ScaleFactor,
    int? RefreshRateMillihertz,
    bool IsPrimary,
    IReadOnlyList<VideoMode> VideoModes
)
{
    /// <summary>Two entries are equal when every fact is, their video modes one by one.</summary>
    public bool Equals(MonitorInfo other) =>
        Name == other.Name
        && Position == other.Position
        && Width == other.Width
        && Height == other.Height
        && ScaleFactor.Equals(other.ScaleFactor)
        && RefreshRateMillihertz == other.RefreshRateMillihertz
        && IsPrimary == other.IsPrimary
        && (
            ReferenceEquals(VideoModes, other.VideoModes)
            || (VideoModes is not null && other.VideoModes is not null && VideoModes.SequenceEqual(other.VideoModes))
        );

    public override int GetHashCode() =>
        HashCode.Combine(Name, Position, Width, Height, ScaleFactor, RefreshRateMillihertz, IsPrimary);
}
