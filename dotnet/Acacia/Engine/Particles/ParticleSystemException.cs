using System.Numerics;

namespace Acacia.Engine.Particles;

/// <summary>A particle system refused a value and keeps the state it had.</summary>
public sealed class ParticleSystemException : InvalidOperationException
{
    /// <summary>The rule the value broke.</summary>
    public ParticleSystemError Error { get; }

    internal ParticleSystemException(ParticleSystemError error, string message)
        : base(message) => Error = error;

    /// <summary>Refuse <paramref name="name"/> as <paramref name="error"/> unless every lane is finite.</summary>
    internal static void RequireFinite(ReadOnlySpan<float> lanes, ParticleSystemError error, string name)
    {
        foreach (float lane in lanes)
        {
            if (!float.IsFinite(lane))
                throw new ParticleSystemException(error, $"{name} must be finite.");
        }
    }

    internal static void RequireFinite(Vector3 value, ParticleSystemError error, string name) =>
        RequireFinite([value.X, value.Y, value.Z], error, name);

    internal static void RequireFinite(Vector4 value, ParticleSystemError error, string name) =>
        RequireFinite([value.X, value.Y, value.Z, value.W], error, name);

    /// <summary>
    /// <paramref name="value"/>, refused as <paramref name="error"/> unless it is finite and not negative.
    /// </summary>
    internal static float RequireNonNegative(float value, ParticleSystemError error, string name) =>
        float.IsFinite(value) && value >= 0f
            ? value
            : throw new ParticleSystemException(error, $"{name} must be finite and not negative.");
}
