using System.Numerics;

namespace Acacia.Engine.Audio;

public readonly record struct AudioAmbisonicOptions
{
    private readonly Quaternion? _rotation;

    public AudioAmbisonicFormat Format { get; init; }
    public AudioAmbisonicSpace Space { get; init; }

    /// <summary>Acacia coordinates: +Z forward, +Y up, +X left. Defaults to no rotation.</summary>
    public Quaternion Rotation
    {
        get => _rotation ?? Quaternion.Identity;
        init => _rotation = AudioUnset.Store(value, Quaternion.Identity);
    }

    internal FfiAudioAmbisonicOptions ToNative()
    {
        if (!EnumGuards.IsDefined(Format))
            throw new ArgumentOutOfRangeException(nameof(Format));
        if (!EnumGuards.IsDefined(Space))
            throw new ArgumentOutOfRangeException(nameof(Space));
        AudioGuards.RequireParameter(
            float.IsFinite(Rotation.X)
                && float.IsFinite(Rotation.Y)
                && float.IsFinite(Rotation.Z)
                && float.IsFinite(Rotation.W)
                && Rotation != new Quaternion(),
            "ambisonic soundfield",
            "soundfield rotation must be finite and nonzero"
        );
        return new()
        {
            Format = (byte)Format,
            Space = (byte)Space,
            RotationX = Rotation.X,
            RotationY = Rotation.Y,
            RotationZ = Rotation.Z,
            RotationW = Rotation.W,
        };
    }

    internal static AudioAmbisonicOptions From(FfiAudioAmbisonicOptions value) =>
        new()
        {
            Format = (AudioAmbisonicFormat)value.Format,
            Space = (AudioAmbisonicSpace)value.Space,
            Rotation = new(value.RotationX, value.RotationY, value.RotationZ, value.RotationW),
        };
}
