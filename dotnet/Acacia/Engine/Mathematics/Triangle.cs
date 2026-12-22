using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A triangle in 3D with corners <see cref="A"/>, <see cref="B"/> and <see cref="C"/>; its front
/// face winds A, B, C counterclockwise.
/// </summary>
public readonly struct Triangle : IEquatable<Triangle>
{
    /// <summary>The first corner.</summary>
    public Vector3 A { get; }

    /// <summary>The second corner.</summary>
    public Vector3 B { get; }

    /// <summary>The third corner.</summary>
    public Vector3 C { get; }

    /// <summary>
    /// The triangle with corners <paramref name="a"/>, <paramref name="b"/> and <paramref name="c"/>.
    /// </summary>
    public Triangle(Vector3 a, Vector3 b, Vector3 c)
    {
        A = a;
        B = b;
        C = c;
    }

    /// <summary>The unit normal of the front face; zero for a degenerate triangle.</summary>
    public Vector3 Normal
    {
        get
        {
            Vector3 cross = Vector3.Cross(B - A, C - A);
            float length = cross.Length();
            return length > 0f ? cross / length : Vector3.Zero;
        }
    }

    /// <summary>The area of the triangle.</summary>
    public float Area => Vector3.Cross(B - A, C - A).Length() * 0.5f;

    /// <summary>The point of the triangle closest to <paramref name="point"/>.</summary>
    public Vector3 ClosestPoint(Vector3 point)
    {
        // Voronoi regions of the corners, then the edges, then the face.
        Vector3 ab = B - A;
        Vector3 ac = C - A;
        Vector3 ap = point - A;
        float d1 = Vector3.Dot(ab, ap);
        float d2 = Vector3.Dot(ac, ap);
        if (d1 <= 0f && d2 <= 0f)
            return A;
        Vector3 bp = point - B;
        float d3 = Vector3.Dot(ab, bp);
        float d4 = Vector3.Dot(ac, bp);
        if (d3 >= 0f && d4 <= d3)
            return B;
        float vc = d1 * d4 - d3 * d2;
        if (vc <= 0f && d1 >= 0f && d3 <= 0f)
            return A + ab * (d1 / (d1 - d3));
        Vector3 cp = point - C;
        float d5 = Vector3.Dot(ab, cp);
        float d6 = Vector3.Dot(ac, cp);
        if (d6 >= 0f && d5 <= d6)
            return C;
        float vb = d5 * d2 - d1 * d6;
        if (vb <= 0f && d2 >= 0f && d6 <= 0f)
            return A + ac * (d2 / (d2 - d6));
        float va = d3 * d6 - d5 * d4;
        if (va <= 0f && d4 - d3 >= 0f && d5 - d6 >= 0f)
            return B + (C - B) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
        float denominator = va + vb + vc;
        // A zero-area triangle has no face region.
        if (denominator <= 0f)
            return A;
        return A + ab * (vb / denominator) + ac * (vc / denominator);
    }

    public bool Equals(Triangle other) => A == other.A && B == other.B && C == other.C;

    public override bool Equals(object? obj) => obj is Triangle other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(A, B, C);

    public override string ToString() => $"Triangle(A={A}, B={B}, C={C})";

    public static bool operator ==(Triangle left, Triangle right) => left.Equals(right);

    public static bool operator !=(Triangle left, Triangle right) => !left.Equals(right);
}
