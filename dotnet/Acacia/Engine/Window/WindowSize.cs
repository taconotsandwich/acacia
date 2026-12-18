namespace Acacia.Engine.Window;

/// <summary>Physical pixel size for a window client area.</summary>
public readonly struct WindowSize : IEquatable<WindowSize>
{
    /// <summary>Width in physical pixels.</summary>
    public int Width { get; }

    /// <summary>Height in physical pixels.</summary>
    public int Height { get; }

    /// <summary>Creates a physical window size.</summary>
    public WindowSize(int width, int height)
    {
        if (width <= 0)
            throw new ArgumentOutOfRangeException(nameof(width), "Width must be greater than zero.");
        if (height <= 0)
            throw new ArgumentOutOfRangeException(nameof(height), "Height must be greater than zero.");

        Width = width;
        Height = height;
    }

    public bool Equals(WindowSize other) => Width == other.Width && Height == other.Height;

    public override bool Equals(object? obj) => obj is WindowSize other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Width, Height);

    public static bool operator ==(WindowSize left, WindowSize right) => left.Equals(right);

    public static bool operator !=(WindowSize left, WindowSize right) => !left.Equals(right);

    public override string ToString() => $"{Width}x{Height}";
}
