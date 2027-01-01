namespace Acacia.Engine.Navigation;

/// <summary>
/// Names a navmesh area, 0 to 63: the tag a polygon carries and an area cost
/// table is indexed by. The default, 0, is the built-in walkable area.
/// </summary>
public readonly record struct NavAreaId
{
    /// <summary>The built-in area agents walk on, at cost 1.</summary>
    public static NavAreaId Walkable => new(0);

    /// <summary>The built-in area no path crosses.</summary>
    public static NavAreaId NotWalkable => new(1);

    /// <summary>The built-in area of off-mesh links.</summary>
    public static NavAreaId Jump => new(2);

    /// <summary>The area index, 0 to 63.</summary>
    public byte Value { get; }

    /// <summary>Name the area <paramref name="value"/>.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="value"/> is above 63.</exception>
    public NavAreaId(byte value)
    {
        if (value >= 64)
            throw new ArgumentOutOfRangeException(nameof(value), value, "Area index must be between 0 and 63.");
        Value = value;
    }
}
