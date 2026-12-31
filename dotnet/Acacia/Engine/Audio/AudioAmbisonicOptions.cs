using System.Numerics;

namespace Acacia.Engine.Audio;

public readonly record struct AudioAmbisonicOptions
{
    public AudioAmbisonicOptions() { }

    public AudioAmbisonicFormat Format { get; init; } = AudioAmbisonicFormat.Ambix;
    public AudioAmbisonicSpace Space { get; init; } = AudioAmbisonicSpace.World;

    /// <summary>Acacia coordinates: +Z forward, +Y up, +X left.</summary>
    public Quaternion Rotation { get; init; } = Quaternion.Identity;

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
