#nullable enable
using System.Numerics;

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
    public RuntimeTexture(int width, int height, TextureFormat format = TextureFormat.Rgba8UnormSrgb)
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
            RuntimeTextureException.ThrowIfFailed(status, "failed to create RuntimeTexture");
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
    /// <paramref name="data"/> is empty or holds no image this build decodes.
    /// </exception>
    /// <exception cref="RuntimeTextureException">
    /// The image is larger than the GPU's textures can be.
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
        if (status == StatusCode.InvalidArgument && RuntimeTextureException.LastError is null)
            throw new ArgumentException(
                NativeErrors.Describe("The bytes hold no image to decode", status),
                nameof(data)
            );
        if (status == StatusCode.Unsupported)
            NativeErrors.ThrowIfFailed(status, "Failed to create a RuntimeTexture from an image");
        RuntimeTextureException.ThrowIfFailed(status, "Failed to create a RuntimeTexture from an image");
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
    /// The native handle, kept after <see cref="Dispose"/> so a
    /// <see cref="TextureRef"/> made from a disposed texture names a stale entry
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

    /// <summary>
    /// Set a single pixel in the CPU-side buffer to <paramref name="value"/>, the channels a
    /// shader reads from it.
    /// </summary>
    /// <remarks>
    /// An sRGB format stores the encoded color, an 8-bit format clamps each channel to 0 to 1, and a
    /// format with fewer channels drops the rest. <see cref="Mathematics.Color.ToLinear"/> gives the
    /// value of a color.
    /// </remarks>
    public void SetPixel(int x, int y, Vector4 value)
    {
        ThrowIfDisposed();
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_set_pixel(_handle, x, y, value.X, value.Y, value.Z, value.W),
            "failed to set RuntimeTexture pixel"
        );
    }

    /// <summary>
    /// The channels a shader reads from a single pixel of the CPU-side buffer. A channel the format
    /// lacks reads 0, or 1 for alpha.
    /// </summary>
    public Vector4 GetPixel(int x, int y)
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
        return new Vector4(r, g, b, a);
    }

    /// <summary>Replace the entire CPU pixel buffer with raw byte data, in the texture's own format.</summary>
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
        byte[] pixels = new byte[CopyPixels([])];
        CopyPixels(pixels);
        return pixels;
    }

    private unsafe int CopyPixels(Span<byte> pixels)
    {
        int length;
        fixed (byte* ptr = pixels)
        {
            ThrowIfFailed(
                NativeMethods.acacia_runtime_texture_get_pixels(_handle, (nint)ptr, pixels.Length, (nint)(&length)),
                "failed to read RuntimeTexture pixel data"
            );
        }
        return length;
    }

    /// <summary>
    /// Upload the CPU buffer to the GPU texture.
    /// </summary>
    public void Apply()
    {
        ThrowIfDisposed();
        ThrowIfFailed(NativeMethods.acacia_runtime_texture_apply(_handle), "failed to apply RuntimeTexture");
    }

    /// <summary>Set how the texture is filtered where a material override draws it.
    /// An interface image follows its own style.</summary>
    public void SetFilterMode(FilterMode mode)
    {
        ThrowIfDisposed();
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_set_filter_mode(_handle, (byte)mode),
            "failed to set RuntimeTexture filter mode"
        );
    }

    /// <summary>Set what a material override draws outside the texture's edges.</summary>
    public void SetWrapMode(TextureWrapMode mode)
    {
        ThrowIfDisposed();
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        ThrowIfFailed(
            NativeMethods.acacia_runtime_texture_set_wrap_mode(_handle, (byte)mode),
            "failed to set RuntimeTexture wrap mode"
        );
    }

    private void Free()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && _ownsHandle)
            NativeMethods.acacia_runtime_texture_destroy(_handle);
    }

    /// <summary>Free the CPU buffer and the GPU texture.</summary>
    public void Dispose()
    {
        Free();
        GC.SuppressFinalize(this);
    }

    ~RuntimeTexture()
    {
        try
        {
            Free();
        }
        catch { }
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(RuntimeTexture));
    }

    private static void ThrowIfFailed(StatusCode status, string message) =>
        RuntimeTextureException.ThrowIfFailed(status, message);
}
