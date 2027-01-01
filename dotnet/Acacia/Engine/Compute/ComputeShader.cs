#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Compute;

/// <summary>
/// A compute shader created from a <see cref="ShaderAsset"/>: it holds the inputs its kernels read
/// and write, and queues their dispatches.
/// </summary>
/// <remarks>
/// <see cref="Kernel"/> and <see cref="Input"/> look a name up once and give the handle every other
/// call takes. Handles stay good when the shader reloads, and a call with one whose name the new
/// source dropped throws. A call that fails throws a <see cref="ComputeShaderException"/>.
/// </remarks>
public sealed class ComputeShader : IDisposable
{
    private ulong _handle;
    private int _disposed;
    private readonly bool _ownsInstance;

    /// <summary>Create a compute shader from a loaded baked shader asset.</summary>
    public ComputeShader(ShaderAsset shader)
    {
        ArgumentNullException.ThrowIfNull(shader);
        ulong handle;
        unsafe
        {
            ComputeShaderException.ThrowIfFailed(
                NativeMethods.acacia_compute_shader_instantiate(shader.Handle, (nint)(&handle)),
                "failed to instantiate baked compute shader"
            );
        }
        if (handle == 0)
            throw new InvalidOperationException("Compute shader instantiation returned an empty handle.");
        _handle = handle;
        _ownsInstance = true;
    }

    internal ComputeShader(ulong handle, bool ownsInstance = false)
    {
        if (handle == 0)
            throw new ArgumentException("ComputeShader handle must be non-zero.", nameof(handle));
        _handle = handle;
        _ownsInstance = ownsInstance;
    }

    internal static ComputeShader WrapBorrowed(ulong handle) => new(handle, ownsInstance: false);

    /// <summary>The native handle (for internal use).</summary>
    internal ulong Handle
    {
        get
        {
            ThrowIfDisposed();
            return _handle;
        }
    }

    /// <summary>The kernel whose entry point is <paramref name="name"/>.</summary>
    public ComputeKernel Kernel(string name)
    {
        ThrowIfDisposed();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        uint slot;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ComputeShaderException.ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_kernel(_handle, (nint)ptr, bytes.Length, (nint)(&slot)),
                    "failed to find compute shader kernel"
                );
            }
        }
        return new ComputeKernel(_handle, slot);
    }

    /// <summary>
    /// The input <paramref name="name"/>: a member of the uniform block, a storage buffer, a sampled
    /// texture or a storage texture that a kernel uses.
    /// </summary>
    public ComputeInput Input(string name)
    {
        ThrowIfDisposed();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        uint slot;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ComputeShaderException.ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_input(_handle, (nint)ptr, bytes.Length, (nint)(&slot)),
                    "failed to find compute shader input"
                );
            }
        }
        return new ComputeInput(_handle, slot);
    }

    /// <summary>Set the scalar float <paramref name="input"/>.</summary>
    public void SetFloat(ComputeInput input, float value)
    {
        ThrowIfDisposed();
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_set_float(_handle, input.Shader, input.Slot, value),
            "failed to set compute shader float input"
        );
    }

    /// <summary>Set the scalar int <paramref name="input"/>.</summary>
    public void SetInt(ComputeInput input, int value)
    {
        ThrowIfDisposed();
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_set_int(_handle, input.Shader, input.Slot, value),
            "failed to set compute shader int input"
        );
    }

    /// <summary>Set the vec4 <paramref name="input"/>.</summary>
    public void SetVector(ComputeInput input, Vector4 value)
    {
        ThrowIfDisposed();
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_set_vector(
                _handle,
                input.Shader,
                input.Slot,
                value.X,
                value.Y,
                value.Z,
                value.W
            ),
            "failed to set compute shader vector input"
        );
    }

    /// <summary>Bind a compute buffer to the storage buffer <paramref name="input"/>.</summary>
    public void SetBuffer(ComputeInput input, ComputeBuffer buffer)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(buffer);
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_set_buffer(_handle, input.Shader, input.Slot, buffer.Handle),
            "failed to bind compute shader buffer"
        );
    }

    /// <summary>Bind a texture reference to the sampled texture <paramref name="input"/>.</summary>
    public void SetTexture(ComputeInput input, TextureRef texture)
    {
        ThrowIfDisposed();
        FfiTextureRef ffi = texture.ToFfi();
        unsafe
        {
            ComputeShaderException.ThrowIfFailed(
                NativeMethods.acacia_compute_shader_set_texture(_handle, input.Shader, input.Slot, (nint)(&ffi)),
                "failed to bind compute shader texture"
            );
        }
    }

    /// <summary>Bind an owned render texture to the write-only storage texture <paramref name="input"/>.</summary>
    public void SetStorageTexture(ComputeInput input, RuntimeRenderTexture texture)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(texture);
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_set_storage_texture(_handle, input.Shader, input.Slot, texture.Handle),
            "failed to bind compute shader storage texture"
        );
    }

    /// <summary>Queue <paramref name="kernel"/> over the given positive numbers of workgroups.</summary>
    /// <param name="kernel">A kernel of this shader, from <see cref="Kernel"/>.</param>
    /// <param name="groupsX">Number of workgroups in X.</param>
    /// <param name="groupsY">Number of workgroups in Y.</param>
    /// <param name="groupsZ">Number of workgroups in Z.</param>
    public void Dispatch(ComputeKernel kernel, int groupsX, int groupsY, int groupsZ)
    {
        ThrowIfDisposed();
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(groupsX);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(groupsY);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(groupsZ);
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_dispatch(
                _handle,
                kernel.Shader,
                kernel.Slot,
                groupsX,
                groupsY,
                groupsZ
            ),
            "failed to dispatch compute shader"
        );
    }

    /// <summary>
    /// Queue <paramref name="kernel"/> over workgroup counts the GPU reads when the dispatch runs:
    /// three <see cref="uint"/> values, X, Y and Z, at <paramref name="argsOffset"/> bytes into
    /// <paramref name="argsBuffer"/>.
    /// </summary>
    /// <param name="kernel">A kernel of this shader, from <see cref="Kernel"/>.</param>
    /// <param name="argsBuffer">The buffer that holds the counts.</param>
    /// <param name="argsOffset">Byte offset of the counts, a multiple of 4.</param>
    public void DispatchIndirect(ComputeKernel kernel, ComputeBuffer argsBuffer, int argsOffset = 0)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(argsBuffer);
        ArgumentOutOfRangeException.ThrowIfNegative(argsOffset);
        ComputeShaderException.ThrowIfFailed(
            NativeMethods.acacia_compute_shader_dispatch_indirect(
                _handle,
                kernel.Shader,
                kernel.Slot,
                argsBuffer.Handle,
                (uint)argsOffset
            ),
            "failed to dispatch compute shader indirectly"
        );
    }

    /// <summary>Release the compute shader resources.</summary>
    public void Dispose()
    {
        ReleaseHandle();
        GC.SuppressFinalize(this);
    }

    ~ComputeShader()
    {
        try
        {
            ReleaseHandle();
        }
        catch { }
    }

    private void ReleaseHandle()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
        {
            ulong handle = _handle;
            _handle = 0;
            if (_ownsInstance && handle != 0)
                NativeMethods.acacia_compute_shader_destroy(handle);
        }
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(ComputeShader));
    }
}
