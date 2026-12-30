#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>
/// A runtime texture whose pixels can be read and written from gameplay code.
/// Wraps a native texture handle via FFI.
/// </summary>
public sealed class RuntimeTexture : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    private readonly bool _ownsHandle;

    /// <summary>
    /// Create a new runtime texture with the given dimensions and format.
    /// </summary>
    public RuntimeTexture(int width, int height, TextureFormat format = TextureFormat.Rgba8Unorm)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("Texture dimensions must be positive.");
        TextureFormatGuards.ThrowIfUnsupportedRuntimeTextureFormat(format, nameof(format));

        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_runtime_texture_create(
                (uint)width,
                (uint)height,
                (byte)format,
                (nint)(&handle)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to create RuntimeTexture", status));
        }
        _handle = handle;
        _ownsHandle = true;
    }

    /// <summary>
    /// Decode the encoded image in <paramref name="data"/> into a new texture
    /// of its size, uploaded to the GPU so it can be drawn at once.
    /// </summary>
    /// <remarks>
    /// The content picks the decoder: PNG, JPEG, BMP, GIF (its first frame)
    /// and the other formats the runtime image codecs recognise by their
    /// signature, or an RGBA8 ATEX texture. Every image becomes RGBA8.
    /// </remarks>
    /// <param name="data">The encoded image.</param>
    /// <param name="srgb">
    /// Whether the pixels are sRGB colors, as images almost always are: the
    /// texture is <see cref="TextureFormat.Rgba8UnormSrgb"/>, which a UI element
    /// can show. Otherwise it is <see cref="TextureFormat.Rgba8Unorm"/>, sampled as
    /// linear values.
    /// </param>
    /// <exception cref="ArgumentException">
    /// <paramref name="data"/> is empty or holds no image this build decodes,
    /// or the image is larger than the GPU's textures can be.
    /// </exception>
    /// <exception cref="PlatformNotSupportedException">
    /// The bytes are no ATEX texture and this build has no runtime image
    /// codecs.
    /// </exception>
    public static RuntimeTexture FromImage(ReadOnlySpan<byte> data, bool srgb = true)
    {
        if (data.IsEmpty)
            throw new ArgumentException("An image needs bytes to decode.", nameof(data));

        ulong handle;
        StatusCode status;
        unsafe
        {
            fixed (byte* ptr = data)
            {
                status = NativeMethods.acacia_runtime_texture_create_from_image(
                    (nint)ptr,
                    data.Length,
                    (byte)(srgb ? 1 : 0),
                    (nint)(&handle)
                );
            }
        }
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(
                NativeErrors.Describe("The bytes hold no image to decode", status),
                nameof(data)
            );
        NativeErrors.ThrowIfFailed(status, "Failed to create a RuntimeTexture from an image");
        return new RuntimeTexture(handle, ownsHandle: true);
    }

    private RuntimeTexture(ulong handle, bool ownsHandle)
    {
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    /// <summary>The native handle (for internal use).</summary>
    internal ulong Handle
    {
        get
        {
            ThrowIfDisposed();
            return _handle;
        }
    }

    /// <summary>
    /// The native handle, kept after <see cref="Destroy"/> so a
    /// <see cref="TextureRef"/> made from a destroyed texture names a stale entry
    /// rather than nothing.
    /// </summary>
    internal ulong LastHandle => _handle;

    internal static RuntimeTexture WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>Width of the texture in pixels.</summary>
    public int Width
    {
        get
        {
            ThrowIfDisposed();
            uint w;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_runtime_texture_get_width(_handle, (nint)(&w)),
                    "failed to read RuntimeTexture width"
                );
            }
            return (int)w;
        }
    }

    /// <summary>Height of the texture in pixels.</summary>
    public int Height
    {
        get
        {
            ThrowIfDisposed();
            uint h;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_runtime_texture_get_height(_handle, (nint)(&h)),
                    "failed to read RuntimeTexture height"
                );
            }
            return (int)h;
        }
    }

    /// <summary>Set a single pixel in the CPU-side buffer.</summary>
    public void SetPixel(int x, int y, Color color)
    {
        ThrowIfDisposed();
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_set_pixel(_handle, x, y, color.R, color.G, color.B, color.A),
            "failed to set RuntimeTexture pixel"
        );
    }

    /// <summary>Get a single pixel from the CPU-side buffer.</summary>
    public Color GetPixel(int x, int y)
    {
        ThrowIfDisposed();
        float r,
            g,
            b,
            a;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_runtime_texture_get_pixel(
                    _handle,
                    x,
                    y,
                    (nint)(&r),
                    (nint)(&g),
                    (nint)(&b),
                    (nint)(&a)
                ),
                "failed to read RuntimeTexture pixel"
            );
        }
        return new Color(r, g, b, a);
    }

    /// <summary>Replace the entire CPU pixel buffer with raw byte data.</summary>
    public void SetPixels(byte[] data)
    {
        ThrowIfDisposed();
        unsafe
        {
            fixed (byte* ptr = data)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_runtime_texture_set_pixels(_handle, (nint)ptr, data.Length),
                    "failed to set RuntimeTexture pixel data"
                );
            }
        }
    }

    /// <summary>Copy the CPU pixel buffer into a new byte array.</summary>
    public byte[] GetPixels()
    {
        ThrowIfDisposed();
        int w = Width;
        int h = Height;
        // Allocate enough for RGBA8 (worst case 4 bpp * w * h).
        // A more precise calculation would use the format's bpp.
        int bufLen = w * h * 16; // generous upper bound
        byte[] buf = new byte[bufLen];
        unsafe
        {
            fixed (byte* ptr = buf)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_runtime_texture_get_pixels(_handle, (nint)ptr, bufLen),
                    "failed to read RuntimeTexture pixel data"
                );
            }
        }
        return buf;
    }

    /// <summary>
    /// Upload the CPU buffer to the GPU texture.
    /// </summary>
    public void Apply(bool updateMipmaps = true)
    {
        ThrowIfDisposed();
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_apply(_handle, (byte)(updateMipmaps ? 1 : 0)),
            "failed to apply RuntimeTexture"
        );
    }

    /// <summary>Set the texture filtering mode.</summary>
    public void SetFilterMode(TextureFilterMode mode)
    {
        ThrowIfDisposed();
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_set_filter_mode(_handle, (byte)mode),
            "failed to set RuntimeTexture filter mode"
        );
    }

    /// <summary>Set the texture wrap mode.</summary>
    public void SetWrapMode(TextureWrapMode mode)
    {
        ThrowIfDisposed();
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_set_wrap_mode(_handle, (byte)mode),
            "failed to set RuntimeTexture wrap mode"
        );
    }

    /// <summary>Release CPU buffer and GPU texture.</summary>
    public void Destroy()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && _ownsHandle)
            NativeMethods.acacia_runtime_texture_destroy(_handle);
    }

    public void Dispose()
    {
        Destroy();
        GC.SuppressFinalize(this);
    }

    ~RuntimeTexture()
    {
        try
        {
            Destroy();
        }
        catch { }
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(RuntimeTexture));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
