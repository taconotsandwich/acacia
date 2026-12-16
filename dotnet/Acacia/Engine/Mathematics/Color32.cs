namespace Acacia.Engine.Mathematics;

/// <summary>Represents an RGBA color with byte components in the 0-255 range.</summary>
public readonly struct Color32 : IEquatable<Color32>
{
    /// <summary>Red component.</summary>
    public byte R { get; }

    /// <summary>Green component.</summary>
    public byte G { get; }

    /// <summary>Blue component.</summary>
    public byte B { get; }

    /// <summary>Alpha (opacity) component.</summary>
    public byte A { get; }

    /// <summary>Creates a color from RGBA byte values.</summary>
    public Color32(byte r, byte g, byte b, byte a = 255)
    {
        R = r;
        G = g;
        B = b;
        A = a;
    }

    public bool Equals(Color32 other) => R == other.R && G == other.G && B == other.B && A == other.A;

    public override bool Equals(object? obj) => obj is Color32 c && Equals(c);

    public override int GetHashCode() => HashCode.Combine(R, G, B, A);

    public static bool operator ==(Color32 a, Color32 b) => a.Equals(b);

    public static bool operator !=(Color32 a, Color32 b) => !a.Equals(b);

    public override string ToString() => $"Color32({R}, {G}, {B}, {A})";
}
