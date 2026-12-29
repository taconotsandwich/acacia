namespace Acacia.Editor;

/// <summary>
/// Immutable CPU-side editor image carrying tightly packed 8-bit RGBA pixels
/// (sRGB color space, straight alpha, rows ordered from top to bottom, with no
/// row padding).
/// </summary>
public sealed class EditorImage
{
    /// <summary>Largest edge length accepted across editor image routes and UI upload.</summary>
    internal const int MaxDimension = 4096;

    /// <summary>Largest raw RGBA8 payload accepted across editor image routes and UI upload (8 MiB).</summary>
    internal const long MaxByteLength = 8L * 1024 * 1024;

    private readonly byte[] _pixels;

    /// <summary>
    /// Creates an immutable editor image by copying tightly packed top-down sRGB
    /// straight-alpha RGBA8 pixels.
    /// </summary>
    /// <param name="width">Image width in pixels (1 to 4096).</param>
    /// <param name="height">Image height in pixels (1 to 4096, within the 8 MiB payload limit).</param>
    /// <param name="rgba8">RGBA8 pixel bytes, length equal to <c>width * height * 4</c>.</param>
    /// <exception cref="ArgumentOutOfRangeException">
    /// Thrown when <paramref name="width"/> or <paramref name="height"/> is zero, negative,
    /// larger than the maximum edge, or implies a payload exceeding the maximum byte size.
    /// </exception>
    /// <exception cref="ArgumentException">
    /// Thrown when <paramref name="rgba8"/> does not have length <c>width * height * 4</c>.
    /// </exception>
    public EditorImage(int width, int height, ReadOnlySpan<byte> rgba8)
    {
        if (width <= 0 || width > MaxDimension)
        {
            throw new ArgumentOutOfRangeException(
                nameof(width),
                width,
                $"Editor image width must be between 1 and {MaxDimension}."
            );
        }

        if (height <= 0 || height > MaxDimension)
        {
            throw new ArgumentOutOfRangeException(
                nameof(height),
                height,
                $"Editor image height must be between 1 and {MaxDimension}."
            );
        }

        long expectedBytes = (long)width * height * 4L;
        if (expectedBytes > MaxByteLength)
        {
            throw new ArgumentOutOfRangeException(
                nameof(height),
                height,
                $"Editor image {width}x{height} requires {expectedBytes} bytes, "
                    + $"exceeding the {MaxByteLength}-byte limit."
            );
        }

        if (rgba8.Length != expectedBytes)
        {
            throw new ArgumentException(
                $"Editor image {width}x{height} requires {expectedBytes} RGBA8 bytes, got {rgba8.Length}.",
                nameof(rgba8)
            );
        }

        Width = width;
        Height = height;
        _pixels = rgba8.ToArray();
    }

    /// <summary>Width of this image in pixels.</summary>
    public int Width { get; }

    /// <summary>Height of this image in pixels.</summary>
    public int Height { get; }

    /// <summary>
    /// Tightly packed RGBA8 pixel bytes (sRGB, straight alpha, rows top-to-bottom, no row padding).
    /// </summary>
    public ReadOnlyMemory<byte> Pixels => _pixels;
}
