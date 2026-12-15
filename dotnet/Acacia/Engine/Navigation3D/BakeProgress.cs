#nullable enable
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Discrete bake pipeline stages reported by
/// <see cref="NavMeshBuilder3D.WithProgressCallback"/>.
/// Mirrors Rust's <c>BakeStage</c>.
/// </summary>
public enum BakeStage : byte
{
    Voxelize = 0,
    BuildRegions = 1,
    TraceContours = 2,
    PolygonMesh = 3,
    DetailMesh = 4,
    Complete = 5,
}

/// <summary>
/// Snapshot of navmesh bake progress delivered to a progress callback.
/// Mirrors Rust's <c>BakeProgress</c>.
/// </summary>
public readonly struct BakeProgress : IEquatable<BakeProgress>
{
    /// <summary>Total number of pipeline steps excluding <see cref="BakeStage.Complete"/>.</summary>
    public const uint StageCount = 5;

    public BakeStage Stage { get; }
    public float Fraction { get; }

    public BakeProgress(BakeStage stage, float fraction)
    {
        NavigationGuards.RequireFinite(fraction, nameof(fraction));
        Stage = stage;
        Fraction = fraction;
    }

    public static BakeProgress ForStage(BakeStage stage) =>
        new(stage, (float)(byte)stage / StageCount);

    public bool Equals(BakeProgress other) =>
        Stage == other.Stage && Fraction.Equals(other.Fraction);

    public override bool Equals(object? obj) => obj is BakeProgress other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Stage, Fraction);

    public static bool operator ==(BakeProgress left, BakeProgress right) => left.Equals(right);

    public static bool operator !=(BakeProgress left, BakeProgress right) => !left.Equals(right);
}
