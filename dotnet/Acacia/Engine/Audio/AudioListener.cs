using System.Numerics;

namespace Acacia.Engine.Audio;

public readonly record struct AudioListener
{
    public Vector3 Position { get; init; }
    public Vector3 Forward { get; init; }
    public Vector3 Up { get; init; }
    public Vector3 Velocity { get; init; }
    public float Volume { get; init; }
    public float Weight { get; init; }
    public bool Enabled { get; init; }

    public AudioListener()
    {
        Forward = Vector3.UnitZ;
        Up = Vector3.UnitY;
        Volume = Weight = 1;
        Enabled = true;
    }

    internal FfiAudioListener ToNative()
    {
        RuntimeReferenceGuards.RequireFiniteComponents(Position, nameof(Position));
        RuntimeReferenceGuards.RequireFiniteComponents(Forward, nameof(Forward));
        RuntimeReferenceGuards.RequireFiniteComponents(Up, nameof(Up));
        RuntimeReferenceGuards.RequireFiniteComponents(Velocity, nameof(Velocity));
        AudioGuards.RequireNonNegative(Volume, nameof(Volume));
        AudioGuards.RequireNonNegative(Weight, nameof(Weight));
        double forwardLength =
            (double)Forward.X * Forward.X + (double)Forward.Y * Forward.Y + (double)Forward.Z * Forward.Z;
        double upLength = (double)Up.X * Up.X + (double)Up.Y * Up.Y + (double)Up.Z * Up.Z;
        double x = (double)Forward.Y * Up.Z - (double)Forward.Z * Up.Y;
        double y = (double)Forward.Z * Up.X - (double)Forward.X * Up.Z;
        double z = (double)Forward.X * Up.Y - (double)Forward.Y * Up.X;
        if (forwardLength == 0 || upLength == 0 || x * x + y * y + z * z < 1e-12 * forwardLength * upLength)
            throw new ArgumentException("Listener orientation requires nonparallel, nonzero axes.");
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
}
