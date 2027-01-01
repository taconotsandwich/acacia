using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>The directions a source is loud in. Unset, it is equally loud all around.</summary>
public readonly record struct AudioCone
{
    private readonly float? _innerAngle;
    private readonly float? _outerAngle;
    private readonly float? _outerGain;
    private readonly Vector3? _forward;

    /// <summary>Full angle in radians within which the gain is 1. Defaults to a whole turn.</summary>
    public float InnerAngle
    {
        get => _innerAngle ?? MathF.Tau;
        init => _innerAngle = AudioUnset.Store(value, MathF.Tau);
    }

    /// <summary>
    /// Full angle in radians beyond which the gain is <see cref="OuterGain"/>. Defaults to a whole turn.
    /// </summary>
    public float OuterAngle
    {
        get => _outerAngle ?? MathF.Tau;
        init => _outerAngle = AudioUnset.Store(value, MathF.Tau);
    }

    /// <summary>Gain outside the cone, from 0 to 1. Defaults to 1.</summary>
    public float OuterGain
    {
        get => _outerGain ?? 1f;
        init => _outerGain = AudioUnset.Store(value, 1f);
    }

    /// <summary>The axis of the cone in the source's space. Defaults to +Z.</summary>
    public Vector3 Forward
    {
        get => _forward ?? Vector3.UnitZ;
        init => _forward = AudioUnset.Store(value, Vector3.UnitZ);
    }

    internal void Validate()
    {
        float forwardLength = Forward.LengthSquared();
        AudioGuards.RequireParameter(
            float.IsFinite(Forward.X)
                && float.IsFinite(Forward.Y)
                && float.IsFinite(Forward.Z)
                && float.IsFinite(forwardLength)
                && forwardLength != 0f
                && InnerAngle is >= 0f and <= MathF.Tau
                && OuterAngle >= InnerAngle
                && OuterAngle <= MathF.Tau
                && OuterGain is >= 0f and <= 1f,
            "cone",
            "requires a finite nonzero forward, 0 <= inner <= outer <= a whole turn in radians and gain in 0..=1"
        );
    }

    internal FfiAudioCone ToNative()
    {
        Validate();
        return new FfiAudioCone
        {
            InnerAngle = InnerAngle,
            OuterAngle = OuterAngle,
            OuterGain = OuterGain,
            ForwardX = Forward.X,
            ForwardY = Forward.Y,
            ForwardZ = Forward.Z,
        };
    }
}
