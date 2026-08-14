#nullable enable
using System;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>
/// A runtime texture whose pixels can be read and written from gameplay code.
/// Wraps a native Texture2D handle via FFI.
/// </summary>
public sealed class Texture2D : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly bool _ownsHandle;

    /// <summary>Texture format codes matching Rust RuntimeTextureFormat.</summary>
    public enum TextureFormat : byte
    {
        RGBA8 = 0,
        RGB8 = 1,
        RG8 = 2,
        R8 = 3,
        RGBA16F = 4,
        RG16F = 5,
        R32F = 6,
        /// <summary>Same bytes as RGBA8 but sampled as sRGB (GPU decodes to linear).</summary>
        RGBA8Srgb = 7,
    }

    /// <summary>Filter mode codes matching Rust FilterMode.</summary>
    public enum FilterMode : byte
    {
        Point = 0,
        Bilinear = 1,
        Trilinear = 2,
    }

    /// <summary>Wrap mode codes matching Rust TextureWrapMode.</summary>
    public enum TextureWrapMode : byte
    {
        Repeat = 0,
        Clamp = 1,
        Mirror = 2,
    }

    /// <summary>
    /// Create a new runtime texture with the given dimensions and format.
    /// </summary>
    public Texture2D(int width, int height, TextureFormat format = TextureFormat.RGBA8)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("Texture dimensions must be positive.");
        EnumGuards.ThrowIfUndefined(format, nameof(format));

        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_texture2d_create(
                (uint)width, (uint)height, (byte)format, (nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to create Texture2D", status));
        }
        _handle = handle;
        _ownsHandle = true;
    }

    private Texture2D(ulong handle, bool ownsHandle)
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

    internal static Texture2D WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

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
                    NativeMethods.acacia_texture2d_get_width(_handle, (nint)(&w)),
                    "failed to read Texture2D width");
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
                    NativeMethods.acacia_texture2d_get_height(_handle, (nint)(&h)),
                    "failed to read Texture2D height");
            }
            return (int)h;
        }
    }

    /// <summary>Set a single pixel in the CPU-side buffer.</summary>
    public void SetPixel(int x, int y, Color color)
    {
        ThrowIfDisposed();
        ThrowIfFailed(
            NativeMethods.acacia_texture2d_set_pixel(_handle, x, y, color.R, color.G, color.B, color.A),
            "failed to set Texture2D pixel");
    }

    /// <summary>Get a single pixel from the CPU-side buffer.</summary>
    public Color GetPixel(int x, int y)
    {
        ThrowIfDisposed();
        float r, g, b, a;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_texture2d_get_pixel(
                    _handle, x, y, (nint)(&r), (nint)(&g), (nint)(&b), (nint)(&a)),
                "failed to read Texture2D pixel");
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
                    NativeMethods.acacia_texture2d_set_pixels(_handle, (nint)ptr, data.Length),
                    "failed to set Texture2D pixel data");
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
                    NativeMethods.acacia_texture2d_get_pixels(_handle, (nint)ptr, bufLen),
                    "failed to read Texture2D pixel data");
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
            NativeMethods.acacia_texture2d_apply(_handle, (byte)(updateMipmaps ? 1 : 0)),
            "failed to apply Texture2D");
    }

    /// <summary>Set the texture filtering mode.</summary>
    public void SetFilterMode(FilterMode mode)
    {
        ThrowIfDisposed();
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        ThrowIfFailed(
            NativeMethods.acacia_texture2d_set_filter_mode(_handle, (byte)mode),
            "failed to set Texture2D filter mode");
    }

    /// <summary>Set the texture wrap mode.</summary>
    public void SetWrapMode(TextureWrapMode mode)
    {
        ThrowIfDisposed();
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        ThrowIfFailed(
            NativeMethods.acacia_texture2d_set_wrap_mode(_handle, (byte)mode),
            "failed to set Texture2D wrap mode");
    }

    /// <summary>Release CPU buffer and GPU texture.</summary>
    public void Destroy()
    {
        if (!_disposed)
        {
            if (_ownsHandle)
                NativeMethods.acacia_texture2d_destroy(_handle);
            _disposed = true;
        }
    }

    public void Dispose()
    {
        Destroy();
        GC.SuppressFinalize(this);
    }

    ~Texture2D()
    {
        Destroy();
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(Texture2D));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
