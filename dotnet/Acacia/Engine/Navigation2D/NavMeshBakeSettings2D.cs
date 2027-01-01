#nullable enable

namespace Acacia.Engine.Navigation2D;

/// <summary>
/// Settings used by the 2D navmesh bake pipeline. Every property reads as its default until it is set.
/// </summary>
public struct NavMeshBakeSettings2D
{
    private int? _maxVertsPerPoly;

    /// <summary>The most vertices of a polygon, 3 to 255; 6 by default.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is out of that range.</exception>
    public int MaxVertsPerPoly
    {
        readonly get => _maxVertsPerPoly ?? 6;
        set
        {
            if (value is < 3 or > byte.MaxValue)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "MaxVertsPerPoly must be between 3 and 255."
                );
            _maxVertsPerPoly = value;
        }
    }

    /// <summary>Settings matching Rust's <c>NavMeshBakeSettings2D::default</c>.</summary>
    public static NavMeshBakeSettings2D Default => default;

    internal readonly FfiNavMeshBakeSettings2D ToNative() => new() { MaxVertsPerPoly = (byte)MaxVertsPerPoly };
}
