using System.Numerics;

namespace Acacia.Engine;

public enum AudioReverbZoneShape : byte
{
    Sphere,
    Box,
}

public readonly record struct AudioReverbZoneBounds
{
    public AudioReverbZoneShape Shape { get; init; }
    public Vector3 Center { get; init; }
    public float Radius { get; init; } = 10;
    public Vector3 HalfExtents { get; init; } = Vector3.One;
    public Quaternion Rotation { get; init; } = Quaternion.Identity;

    public AudioReverbZoneBounds() { }

    public static AudioReverbZoneBounds Sphere(Vector3 center, float radius) => new()
    {
        Center = center, Radius = radius,
    };

    public static AudioReverbZoneBounds Box(Vector3 center, Vector3 halfExtents, Quaternion rotation) => new()
    {
        Shape = AudioReverbZoneShape.Box, Center = center, HalfExtents = halfExtents, Rotation = rotation,
    };

    internal void Validate()
    {
        RequireFinite(Center, nameof(Center));
        if (Shape == AudioReverbZoneShape.Sphere)
        {
            if (!float.IsFinite(Radius) || Radius <= 0)
                throw new ArgumentOutOfRangeException(nameof(Radius));
        }
        else if (Shape == AudioReverbZoneShape.Box)
        {
            RequireFinite(HalfExtents, nameof(HalfExtents));
            if (HalfExtents.X <= 0 || HalfExtents.Y <= 0 || HalfExtents.Z <= 0)
                throw new ArgumentOutOfRangeException(nameof(HalfExtents));
            if (!float.IsFinite(Rotation.X) || !float.IsFinite(Rotation.Y) || !float.IsFinite(Rotation.Z) || !float.IsFinite(Rotation.W))
                throw new ArgumentOutOfRangeException(nameof(Rotation));
            double length = (double)Rotation.X * Rotation.X + (double)Rotation.Y * Rotation.Y +
                (double)Rotation.Z * Rotation.Z + (double)Rotation.W * Rotation.W;
            if (length <= 1e-24)
                throw new ArgumentOutOfRangeException(nameof(Rotation));
        }
        else
            throw new ArgumentOutOfRangeException(nameof(Shape));
    }

    private static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name);
    }
}

public readonly record struct AudioReverbZoneOptions
{
    public AudioBusId Bus { get; init; }
    public AudioReverbZoneBounds Bounds { get; init; } = new();
    public float Level { get; init; } = 1;
    public float BlendDistance { get; init; } = 5;
    public float FadeSeconds { get; init; } = 0.05f;
    public int Priority { get; init; }
    public byte ListenerMask { get; init; } = byte.MaxValue;
    public bool Enabled { get; init; } = true;

    public AudioReverbZoneOptions() { }

    internal FfiAudioReverbZone ToNative()
    {
        Bounds.Validate();
        AudioGuards.RequireNonNegative(Level, nameof(Level));
        AudioGuards.RequireNonNegative(BlendDistance, nameof(BlendDistance));
        if (!float.IsFinite(FadeSeconds) || FadeSeconds < 0 || FadeSeconds > 60)
            throw new ArgumentOutOfRangeException(nameof(FadeSeconds));
        Vector3 size = Bounds.Shape == AudioReverbZoneShape.Sphere ? new(Bounds.Radius, 0, 0) : Bounds.HalfExtents;
        Quaternion rotation = Bounds.Shape == AudioReverbZoneShape.Sphere ? Quaternion.Identity : Bounds.Rotation;
        return new FfiAudioReverbZone
        {
            Bus = Bus.Value, Shape = (byte)Bounds.Shape,
            CenterX = Bounds.Center.X, CenterY = Bounds.Center.Y, CenterZ = Bounds.Center.Z,
            SizeX = size.X, SizeY = size.Y, SizeZ = size.Z,
            RotationX = rotation.X, RotationY = rotation.Y, RotationZ = rotation.Z, RotationW = rotation.W,
            Level = Level, BlendDistance = BlendDistance, FadeSeconds = FadeSeconds,
            Priority = Priority, ListenerMask = ListenerMask, Enabled = Enabled ? (byte)1 : (byte)0,
        };
    }

    internal static AudioReverbZoneOptions FromNative(FfiAudioReverbZone value) => new()
    {
        Bus = new AudioBusId(value.Bus),
        Bounds = value.Shape == 0
            ? AudioReverbZoneBounds.Sphere(new(value.CenterX, value.CenterY, value.CenterZ), value.SizeX)
            : AudioReverbZoneBounds.Box(new(value.CenterX, value.CenterY, value.CenterZ), new(value.SizeX, value.SizeY, value.SizeZ),
                new(value.RotationX, value.RotationY, value.RotationZ, value.RotationW)),
        Level = value.Level, BlendDistance = value.BlendDistance, FadeSeconds = value.FadeSeconds,
        Priority = value.Priority, ListenerMask = value.ListenerMask, Enabled = value.Enabled != 0,
    };
}
