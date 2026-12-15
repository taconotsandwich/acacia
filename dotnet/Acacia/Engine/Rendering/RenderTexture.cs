#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Render texture format codes matching Rust RenderTextureFormat.</summary>
public enum RenderTextureFormat : byte
{
    /// Bgra8Unorm -- matches swapchain format.
    Default = 0,
    /// HDR rendering.
    Rgba16Float = 1,
    /// Depth-only / shadow maps.
    R32Float = 2,
    /// Full-precision HDR rendering.
    Rgba32Float = 3,
    /// Packed HDR rendering.
    Rg11B10Ufloat = 4,
}

/// <summary>
/// An offscreen render target texture.
/// Wraps a native RenderTexture handle via FFI.
/// </summary>
public sealed class RenderTexture : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly bool _ownsHandle;
    private readonly RenderTextureFormat? _format;

    public RenderTexture(RenderTextureDescriptor descriptor)
        : this(descriptor.Width, descriptor.Height, descriptor.Format)
    {
    }

    /// <summary>
    /// Create a new render texture with the given dimensions and format.
    /// </summary>
    public RenderTexture(int width, int height, RenderTextureFormat format = RenderTextureFormat.Default)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("RenderTexture dimensions must be positive.");
        EnumGuards.ThrowIfUndefined(format, nameof(format));

        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_render_texture_create(
                (uint)width, (uint)height, (byte)format, (nint)(&handle));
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

    internal static RenderTexture WrapBorrowed(ulong handle)
    {
        return new RenderTexture(handle, ownsHandle: false);
    }

    public static RenderTexture CreateHdr(int width, int height)
    {
        return new RenderTexture(width, height, RenderTextureFormat.Rgba16Float);
    }

    public static RenderTexture CreateLdr(int width, int height)
    {
        return new RenderTexture(width, height, RenderTextureFormat.Default);
    }

    /// <summary>True when this wrapper was constructed with a known managed descriptor.</summary>
    public bool IsFormatKnown => _format.HasValue;

    /// <summary>Color format requested for this render texture.</summary>
    public RenderTextureFormat TextureFormat
    {
        get
        {
            ThrowIfDisposed();
            return _format ?? throw new InvalidOperationException("Format is not available for a borrowed RenderTexture handle.");
        }
    }

    /// <summary>True for floating-point HDR render textures.</summary>
    public bool IsHdr
    {
        get
        {
            ThrowIfDisposed();
            return _format is RenderTextureFormat.Rgba16Float
                or RenderTextureFormat.Rgba32Float
                or RenderTextureFormat.Rg11B10Ufloat;
        }
    }

    internal bool CanUseAsCameraTarget
    {
        get
        {
            ThrowIfDisposed();
            return _format != RenderTextureFormat.R32Float;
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
                    "failed to read RenderTexture width");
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
                    "failed to read RenderTexture height");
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
            _handle = 0;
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

public readonly record struct RenderTextureDescriptor
{
    public RenderTextureDescriptor(int width, int height, RenderTextureFormat format = RenderTextureFormat.Default)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("RenderTexture dimensions must be positive.");
        EnumGuards.ThrowIfUndefined(format, nameof(format));

        Width = width;
        Height = height;
        Format = format;
    }

    public int Width { get; }
    public int Height { get; }
    public RenderTextureFormat Format { get; }
    public bool IsHdr => Format is RenderTextureFormat.Rgba16Float
        or RenderTextureFormat.Rgba32Float or RenderTextureFormat.Rg11B10Ufloat;

    public static RenderTextureDescriptor Hdr(int width, int height)
    {
        return new RenderTextureDescriptor(width, height, RenderTextureFormat.Rgba16Float);
    }

    public static RenderTextureDescriptor Ldr(int width, int height)
    {
        return new RenderTextureDescriptor(width, height, RenderTextureFormat.Default);
    }
}
