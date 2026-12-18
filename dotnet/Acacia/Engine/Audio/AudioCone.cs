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
        RuntimeReferenceGuards.RequireFiniteComponents(Forward, nameof(Forward));
        AudioGuards.RequirePositive(Forward.LengthSquared(), nameof(Forward));
        RuntimeReferenceGuards.RequireFinite(InnerAngle, nameof(InnerAngle));
        RuntimeReferenceGuards.RequireFinite(OuterAngle, nameof(OuterAngle));
        ArgumentOutOfRangeException.ThrowIfLessThan(InnerAngle, 0f);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(InnerAngle, 360f);
        ArgumentOutOfRangeException.ThrowIfLessThan(OuterAngle, InnerAngle);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(OuterAngle, 360f);
        AudioGuards.RequireMasterVolume(OuterGain, nameof(OuterGain));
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
