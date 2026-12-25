#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record BoneMask(IReadOnlyList<float> Weights)
{
    public static BoneMask From(params float[] weights)
    {
        ArgumentNullException.ThrowIfNull(weights);
        if (weights.Length == 0)
            throw new ArgumentException("Bone mask must contain at least one weight.", nameof(weights));
        foreach (var weight in weights)
            AnimationGraph3D.RequireWeight(weight, nameof(weights));
        return new BoneMask(weights.ToArray());
    }
}
