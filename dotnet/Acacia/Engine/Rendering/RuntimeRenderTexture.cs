#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// An offscreen render target texture.
/// Wraps a native RuntimeRenderTexture handle via FFI.
/// </summary>
public sealed class RuntimeRenderTexture : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    private readonly bool _ownsHandle;
    private readonly TextureFormat? _format;

    public RuntimeRenderTexture(RenderTextureDescriptor descriptor)
        : this(descriptor.Width, descriptor.Height, descriptor.Format) { }

    /// <summary>
    /// Create a new render texture with the given dimensions and format.
    /// </summary>
    public RuntimeRenderTexture(int width, int height, TextureFormat format = TextureFormat.Rgba8UnormSrgb)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("RuntimeRenderTexture dimensions must be positive.");
        TextureFormatGuards.ThrowIfUnsupportedRenderTextureFormat(format, nameof(format));

        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_runtime_render_texture_create(
                (uint)width,
                (uint)height,
                (byte)format,
                (nint)(&handle)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("failed to create RuntimeRenderTexture", status)
                );
        }
        _handle = handle;
        _ownsHandle = true;
        _format = format;
    }

    private RuntimeRenderTexture(ulong handle, bool ownsHandle)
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

    internal static RuntimeRenderTexture WrapBorrowed(ulong handle)
    {
        return new RuntimeRenderTexture(handle, ownsHandle: false);
    }

    public static RuntimeRenderTexture CreateHdr(int width, int height)
    {
        return new RuntimeRenderTexture(width, height, TextureFormat.Rgba16Float);
    }

    public static RuntimeRenderTexture CreateLdr(int width, int height)
    {
        return new RuntimeRenderTexture(width, height, TextureFormat.Rgba8UnormSrgb);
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
                ?? throw new InvalidOperationException(
                    "Format is not available for a borrowed RuntimeRenderTexture handle."
                );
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
                    NativeMethods.acacia_runtime_render_texture_get_width(_handle, (nint)(&w)),
                    "failed to read RuntimeRenderTexture width"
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
                    NativeMethods.acacia_runtime_render_texture_get_height(_handle, (nint)(&h)),
                    "failed to read RuntimeRenderTexture height"
                );
            }
            return (int)h;
        }
    }

    /// <summary>Release GPU resources. Can be called explicitly or via Dispose.</summary>
    public void Release()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && _ownsHandle)
            NativeMethods.acacia_runtime_render_texture_destroy(_handle);
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    ~RuntimeRenderTexture()
    {
        try
        {
            Release();
        }
        catch { }
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(RuntimeRenderTexture));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
