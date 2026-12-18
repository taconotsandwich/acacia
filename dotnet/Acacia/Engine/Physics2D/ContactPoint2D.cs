#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>A single 2D contact point from a collision.</summary>
public readonly struct ContactPoint2D
{
    /// <summary>The world-space position of the contact.</summary>
    public Vector2 Position { get; }

    /// <summary>The contact normal pointing from the reporting entity toward the other.</summary>
    public Vector2 Normal { get; }

    /// <summary>The penetration depth at this contact point.</summary>
    public float Penetration { get; }

    /// <summary>The impulse magnitude applied at this contact point.</summary>
    public float NormalImpulse { get; }

    public ContactPoint2D(Vector2 position, Vector2 normal, float penetration, float normalImpulse)
    {
        Position = position;
        Normal = normal;
        Penetration = penetration;
        NormalImpulse = normalImpulse;
    }
}
#endif
