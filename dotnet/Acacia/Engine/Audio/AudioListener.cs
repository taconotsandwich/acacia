using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>Where one listener hears from. Unset, it faces +Z at the origin with full volume.</summary>
public readonly record struct AudioListener
{
    private readonly Vector3? _forward;
    private readonly Vector3? _up;
    private readonly float? _volume;
    private readonly float? _weight;
    private readonly bool _disabled;

    public Vector3 Position { get; init; }

    /// <summary>Where the listener faces. Defaults to +Z.</summary>
    public Vector3 Forward
    {
        get => _forward ?? Vector3.UnitZ;
        init => _forward = AudioUnset.Store(value, Vector3.UnitZ);
    }

    /// <summary>Which way is up for the listener. Defaults to +Y.</summary>
    public Vector3 Up
    {
        get => _up ?? Vector3.UnitY;
        init => _up = AudioUnset.Store(value, Vector3.UnitY);
    }

    public Vector3 Velocity { get; init; }

    /// <summary>Linear volume of everything the listener hears. Defaults to 1.</summary>
    public float Volume
    {
        get => _volume ?? 1f;
        init => _volume = AudioUnset.Store(value, 1f);
    }

    /// <summary>The listener's share when several blend. Defaults to 1.</summary>
    public float Weight
    {
        get => _weight ?? 1f;
        init => _weight = AudioUnset.Store(value, 1f);
    }

    /// <summary>Whether the listener hears anything. Defaults to true.</summary>
    public bool Enabled
    {
        get => !_disabled;
        init => _disabled = !value;
    }

    internal FfiAudioListener ToNative()
    {
        double forwardLength =
            (double)Forward.X * Forward.X + (double)Forward.Y * Forward.Y + (double)Forward.Z * Forward.Z;
        double upLength = (double)Up.X * Up.X + (double)Up.Y * Up.Y + (double)Up.Z * Up.Z;
        double x = (double)Forward.Y * Up.Z - (double)Forward.Z * Up.Y;
        double y = (double)Forward.Z * Up.X - (double)Forward.X * Up.Z;
        double z = (double)Forward.X * Up.Y - (double)Forward.Y * Up.X;
        AudioGuards.RequireParameter(
            IsFinite(Position)
                && IsFinite(Forward)
                && IsFinite(Up)
                && IsFinite(Velocity)
                && forwardLength != 0
                && upLength != 0
                && x * x + y * y + z * z >= 1e-12 * forwardLength * upLength
                && float.IsFinite(Volume)
                && Volume >= 0f
                && float.IsFinite(Weight)
                && Weight >= 0f,
            "listener",
            "pose must be finite with nonparallel orientation axes; volume and weight must be finite and nonnegative"
        );
        return new()
        {
            PositionX = Position.X,
            PositionY = Position.Y,
            PositionZ = Position.Z,
            ForwardX = Forward.X,
            ForwardY = Forward.Y,
            ForwardZ = Forward.Z,
            UpX = Up.X,
            UpY = Up.Y,
            UpZ = Up.Z,
            VelocityX = Velocity.X,
            VelocityY = Velocity.Y,
            VelocityZ = Velocity.Z,
            Volume = Volume,
            Weight = Weight,
            Enabled = Enabled ? (byte)1 : (byte)0,
        };
    }

    internal static AudioListener FromNative(FfiAudioListener value) =>
        new()
        {
            Position = new(value.PositionX, value.PositionY, value.PositionZ),
            Forward = new(value.ForwardX, value.ForwardY, value.ForwardZ),
            Up = new(value.UpX, value.UpY, value.UpZ),
            Velocity = new(value.VelocityX, value.VelocityY, value.VelocityZ),
            Volume = value.Volume,
            Weight = value.Weight,
            Enabled = value.Enabled != 0,
        };

    private static bool IsFinite(Vector3 value) =>
        float.IsFinite(value.X) && float.IsFinite(value.Y) && float.IsFinite(value.Z);
}
