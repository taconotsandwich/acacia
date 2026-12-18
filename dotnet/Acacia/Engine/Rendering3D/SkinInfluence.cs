using System.Runtime.InteropServices;

namespace Acacia.Engine.Rendering3D;

/// <summary>Four-joint skinning weights for one mesh vertex.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct SkinInfluence : IEquatable<SkinInfluence>
{
    public ushort Joint0;
    public ushort Joint1;
    public ushort Joint2;
    public ushort Joint3;
    public float Weight0;
    public float Weight1;
    public float Weight2;
    public float Weight3;

    public SkinInfluence(
        ushort joint0,
        ushort joint1,
        ushort joint2,
        ushort joint3,
        float weight0,
        float weight1,
        float weight2,
        float weight3
    )
    {
        Joint0 = joint0;
        Joint1 = joint1;
        Joint2 = joint2;
        Joint3 = joint3;
        Weight0 = weight0;
        Weight1 = weight1;
        Weight2 = weight2;
        Weight3 = weight3;
    }

    public bool Equals(SkinInfluence other) =>
        Joint0 == other.Joint0
        && Joint1 == other.Joint1
        && Joint2 == other.Joint2
        && Joint3 == other.Joint3
        && Weight0.Equals(other.Weight0)
        && Weight1.Equals(other.Weight1)
        && Weight2.Equals(other.Weight2)
        && Weight3.Equals(other.Weight3);

    public override bool Equals(object? obj) => obj is SkinInfluence other && Equals(other);

    public override int GetHashCode() =>
        HashCode.Combine(Joint0, Joint1, Joint2, Joint3, Weight0, Weight1, Weight2, Weight3);

    public static bool operator ==(SkinInfluence left, SkinInfluence right) => left.Equals(right);

    public static bool operator !=(SkinInfluence left, SkinInfluence right) => !left.Equals(right);
}
