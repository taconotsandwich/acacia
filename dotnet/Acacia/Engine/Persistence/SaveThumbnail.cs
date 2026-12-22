namespace Acacia.Engine.Persistence;

/// <summary>
/// A save's preview image, stored in its slot: RGBA8 pixels, four bytes a pixel, the top row
/// first.
/// </summary>
public sealed partial class SaveThumbnail
{
    private readonly byte[] _pixels;

    /// <summary>
    /// A <paramref name="width"/> by <paramref name="height"/> thumbnail of a copy of
    /// <paramref name="pixels"/>, which hold exactly <c>width * height</c> RGBA8 pixels. Both
    /// sides are at least one pixel.
    /// </summary>
    public SaveThumbnail(int width, int height, byte[] pixels)
    {
        Validate(width, height, pixels);
        Width = width;
        Height = height;
        _pixels = (byte[])pixels.Clone();
    }

    /// <summary>The width in pixels.</summary>
    public int Width { get; }

    /// <summary>The height in pixels.</summary>
    public int Height { get; }

    /// <summary>The RGBA8 pixels, four bytes a pixel, the top row first.</summary>
    public ReadOnlyMemory<byte> Pixels => _pixels;

    internal ReadOnlySpan<byte> PixelSpan => _pixels;

    /// <summary>
    /// The thumbnail of a <paramref name="width"/> by <paramref name="height"/> RGBA8 image, shrunk
    /// to fit <paramref name="maxWidth"/> by <paramref name="maxHeight"/> with its aspect kept. Each
    /// pixel of a shrunk image is the rounded mean of the source pixels its box covers. An image
    /// that already fits keeps its size.
    /// </summary>
    internal static SaveThumbnail Fit(int width, int height, byte[] pixels, int maxWidth, int maxHeight)
    {
        Validate(width, height, pixels);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maxWidth);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maxHeight);
        double scale = Math.Min(1.0, Math.Min((double)maxWidth / width, (double)maxHeight / height));
        int fitWidth = Math.Clamp((int)Math.Round(width * scale), 1, maxWidth);
        int fitHeight = Math.Clamp((int)Math.Round(height * scale), 1, maxHeight);
        if (fitWidth == width && fitHeight == height)
            return new SaveThumbnail(width, height, pixels);

        var fitted = new byte[fitWidth * fitHeight * 4];
        for (int y = 0; y < fitHeight; y++)
        {
            int top = (int)((long)y * height / fitHeight);
            int bottom = Math.Max(top + 1, (int)((long)(y + 1) * height / fitHeight));
            for (int x = 0; x < fitWidth; x++)
            {
                int left = (int)((long)x * width / fitWidth);
                int right = Math.Max(left + 1, (int)((long)(x + 1) * width / fitWidth));
                long count = (long)(bottom - top) * (right - left);
                for (int channel = 0; channel < 4; channel++)
                {
                    long sum = 0;
                    for (int row = top; row < bottom; row++)
                    for (int column = left; column < right; column++)
                        sum += pixels[((row * width) + column) * 4 + channel];
                    fitted[((y * fitWidth) + x) * 4 + channel] = (byte)((sum + (count / 2)) / count);
                }
            }
        }
        return new SaveThumbnail(fitWidth, fitHeight, fitted);
    }

    private static void Validate(int width, int height, byte[] pixels)
    {
        ArgumentNullException.ThrowIfNull(pixels);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(width);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(height);
        long expected = (long)width * height * 4;
        if (pixels.Length != expected)
            throw new ArgumentException(
                $"A {width}x{height} save thumbnail holds {expected} RGBA8 bytes, found {pixels.Length}.",
                nameof(pixels)
            );
    }
}
