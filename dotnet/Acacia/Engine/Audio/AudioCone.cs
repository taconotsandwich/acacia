using System.Numerics;

namespace Acacia.Engine.Audio;

public readonly record struct AudioCone
{
    public AudioCone() { }

    public float InnerAngle { get; init; } = 360f;
    public float OuterAngle { get; init; } = 360f;
    public float OuterGain { get; init; } = 1f;
    public Vector3 Forward { get; init; } = Vector3.UnitZ;

    public static AudioCone Omnidirectional => new();

    internal void Validate()
    {
        float forwardLength = Forward.LengthSquared();
        AudioGuards.RequireParameter(
            float.IsFinite(Forward.X)
                && float.IsFinite(Forward.Y)
                && float.IsFinite(Forward.Z)
                && float.IsFinite(forwardLength)
                && forwardLength != 0f
                && InnerAngle is >= 0f and <= 360f
                && OuterAngle >= InnerAngle
                && OuterAngle <= 360f
                && OuterGain is >= 0f and <= 1f,
            "cone",
            "requires a finite nonzero forward, 0 <= inner <= outer <= 360 degrees and gain in 0..=1"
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
