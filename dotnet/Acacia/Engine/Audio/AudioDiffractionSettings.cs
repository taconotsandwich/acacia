namespace Acacia.Engine.Audio;

/// <summary>How the angle around a portal's edge becomes obstruction.</summary>
public sealed record AudioDiffractionSettings
{
    /// <summary>The longest chain of portals sound follows. Zero turns diffraction off.</summary>
    public byte MaxPortals { get; init; } = 4;

    /// <summary>
    /// Ascending points, with the angle in radians from 0 to pi and obstruction from 0 to 1. Between two points
    /// <see cref="Shape"/> bends the way; beyond the ends the nearest point holds.
    /// </summary>
    public IReadOnlyList<(float Angle, float Obstruction)> Points { get; init; } = [(0f, 0f), (MathF.PI, 1f)];

    public CurveShape Shape { get; init; }
}
