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
    internal EntityRef Entity { get; }

    private AudioPlacement(byte kind, Vector3 position, EntityRef entity)
    {
        Kind = kind;
        Position = position;
        Entity = entity;
    }

    public static AudioPlacement At2D(Vector2 position)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return new AudioPlacement(KindAt2D, new Vector3(position.X, position.Y, 0f), default);
    }

    public static AudioPlacement At3D(Vector3 position)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return new AudioPlacement(KindAt3D, position, default);
    }

    public static AudioPlacement Attached2D(EntityRef entity) => new AudioPlacement(KindAttached2D, default, entity);

    public static AudioPlacement Attached3D(EntityRef entity) => new AudioPlacement(KindAttached3D, default, entity);

    internal FfiAudioPlacement ToFfi() =>
        new()
        {
            Entity = Entity.Inner,
            X = Position.X,
            Y = Position.Y,
            Z = Position.Z,
            Kind = Kind,
        };
}
