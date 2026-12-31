using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>Where a spatial audio voice or event plays in the world.</summary>
public readonly record struct AudioPlacement
{
    internal const byte KindAt2D = 1;
    internal const byte KindAt3D = 2;
    internal const byte KindAttached2D = 3;
    internal const byte KindAttached3D = 4;

    internal byte Kind { get; }
    internal Vector3 Position { get; }
    internal Entity Entity { get; }

    private AudioPlacement(byte kind, Vector3 position, Entity entity)
    {
        Kind = kind;
        Position = position;
        Entity = entity;
    }

    public static AudioPlacement At2D(Vector2 position) =>
        RequireFinite(new AudioPlacement(KindAt2D, new Vector3(position.X, position.Y, 0f), default));

    public static AudioPlacement At3D(Vector3 position) =>
        RequireFinite(new AudioPlacement(KindAt3D, position, default));

    public static AudioPlacement Attached2D(Entity entity) => new AudioPlacement(KindAttached2D, default, entity);

    public static AudioPlacement Attached3D(Entity entity) => new AudioPlacement(KindAttached3D, default, entity);

    private static AudioPlacement RequireFinite(AudioPlacement placement)
    {
        AudioGuards.RequireParameter(AudioGuards.IsFinitePosition(placement), "position", "must be finite");
        return placement;
    }

    internal FfiAudioPlacement ToFfi() =>
        new()
        {
            Entity = Entity,
            X = Position.X,
            Y = Position.Y,
            Z = Position.Z,
            Kind = Kind,
        };
}
