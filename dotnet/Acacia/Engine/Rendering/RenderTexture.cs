#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// An offscreen render target texture.
/// Wraps a native RenderTexture handle via FFI.
/// </summary>
public sealed class RenderTexture : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly bool _ownsHandle;
    private readonly TextureFormat? _format;

    public RenderTexture(RenderTextureDescriptor descriptor)
        : this(descriptor.Width, descriptor.Height, descriptor.Format) { }

    /// <summary>
    /// Create a new render texture with the given dimensions and format.
    /// </summary>
    public RenderTexture(int width, int height, TextureFormat format = TextureFormat.Rgba8UnormSrgb)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("RenderTexture dimensions must be positive.");
        TextureFormatGuards.ThrowIfUnsupportedRenderTextureFormat(format, nameof(format));

        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_render_texture_create(
                (uint)width,
                (uint)height,
                (byte)format,
                (nint)(&handle)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("failed to create RenderTexture", status));
        }
        _handle = handle;
        _ownsHandle = true;
        _format = format;
    }

    private RenderTexture(ulong handle, bool ownsHandle)
    {
        _handle = handle;
        _ownsHandle = ownsHandle;
        _format = null;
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
    /// The native handle, kept after <see cref="Release"/> so a
    /// <see cref="TextureRef"/> made from a released texture names a stale entry
    /// rather than nothing.
    /// </summary>
    internal ulong LastHandle => _handle;

    internal static RenderTexture WrapBorrowed(ulong handle)
    {
        return new RenderTexture(handle, ownsHandle: false);
    }

    public static RenderTexture CreateHdr(int width, int height)
    {
        return new RenderTexture(width, height, TextureFormat.Rgba16Float);
    }

    public static RenderTexture CreateLdr(int width, int height)
    {
        return new RenderTexture(width, height, TextureFormat.Rgba8UnormSrgb);
    }

    /// <summary>True when this wrapper was constructed with a known managed descriptor.</summary>
    public bool IsFormatKnown => _format.HasValue;

    /// <summary>Color format requested for this render texture.</summary>
    public TextureFormat Format
    {
        get
        {
            ThrowIfDisposed();
            return _format
                ?? throw new InvalidOperationException("Format is not available for a borrowed RenderTexture handle.");
        }
    }

    /// <summary>True for floating-point HDR render textures.</summary>
    public bool IsHdr
    {
        get
        {
            ThrowIfDisposed();
            return _format is TextureFormat.Rgba16Float or TextureFormat.Rgba32Float or TextureFormat.Rg11B10Ufloat;
        }
    }

    internal bool CanUseAsCameraTarget
    {
        get
        {
            ThrowIfDisposed();
            return _format != TextureFormat.R32Float;
        }
    }

    /// <summary>Width of the render texture in pixels.</summary>
    public int Width
    {
        get
        {
            ThrowIfDisposed();
            uint w;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_texture_get_width(_handle, (nint)(&w)),
                    "failed to read RenderTexture width"
                );
            }
            return (int)w;
        }
    }

    /// <summary>Height of the render texture in pixels.</summary>
    public int Height
    {
        get
        {
            ThrowIfDisposed();
            uint h;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_texture_get_height(_handle, (nint)(&h)),
                    "failed to read RenderTexture height"
                );
            }
            return (int)h;
        }
    }

    /// <summary>Release GPU resources. Can be called explicitly or via Dispose.</summary>
    public void Release()
    {
        if (!_disposed)
        {
            if (_ownsHandle)
            {
                NativeMethods.acacia_render_texture_destroy(_handle);
            }
            _disposed = true;
        }
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    ~RenderTexture()
    {
        Release();
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(RenderTexture));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
