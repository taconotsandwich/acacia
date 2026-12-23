using System.Runtime.InteropServices;

namespace Acacia.Engine.Rendering3D;

/// <summary>One joint's influence on one mesh vertex.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct SkinInfluence : IEquatable<SkinInfluence>
{
    /// <summary>The joint's index in the skin matrix palette.</summary>
    public ushort Joint;

    /// <summary>How much of the joint's transform the vertex takes.</summary>
    public float Weight;

    public SkinInfluence(ushort joint, float weight)
    {
        Joint = joint;
        Weight = weight;
    }

    public bool Equals(SkinInfluence other) => Joint == other.Joint && Weight.Equals(other.Weight);

    public override bool Equals(object? obj) => obj is SkinInfluence other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Joint, Weight);

    public static bool operator ==(SkinInfluence left, SkinInfluence right) => left.Equals(right);

    public static bool operator !=(SkinInfluence left, SkinInfluence right) => !left.Equals(right);
}
