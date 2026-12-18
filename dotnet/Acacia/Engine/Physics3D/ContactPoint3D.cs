#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>A single contact point from a collision.</summary>
public readonly struct ContactPoint3D
{
    /// <summary>The world-space position of the contact.</summary>
    public Vector3 Position { get; }

    /// <summary>The contact normal pointing from the reporting entity toward the other.</summary>
    public Vector3 Normal { get; }

    /// <summary>The penetration depth at this contact point.</summary>
    public float Penetration { get; }

    /// <summary>The impulse magnitude applied at this contact point.</summary>
    public float NormalImpulse { get; }

    public ContactPoint3D(Vector3 position, Vector3 normal, float penetration, float normalImpulse)
    {
        Position = position;
        Normal = normal;
        Penetration = penetration;
        NormalImpulse = normalImpulse;
    }
}
#endif
