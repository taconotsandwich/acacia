#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Compute;

/// <summary>
/// A compute shader created from a <see cref="ShaderAsset"/>: it holds the parameters, buffers and
/// textures its kernels read, and queues their dispatches.
/// </summary>
public sealed class ComputeShader : IDisposable
{
    private const int IndirectArgumentsSize = 3 * sizeof(uint);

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
            ThrowIfFailed(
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

    /// <summary>
    /// Find a kernel index by entry point name.
    /// </summary>
    public int FindKernel(string name)
    {
        if (TryFindKernel(name, out int index))
            return index;
        throw new InvalidOperationException($"Compute shader kernel '{name}' was not found.");
    }

    /// <summary>
    /// Try to find a kernel index by entry point name.
    /// </summary>
    public bool TryFindKernel(string name, out int index)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        ulong handle = Handle;
        int foundIndex;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_compute_shader_find_kernel(
                    handle,
                    (nint)ptr,
                    bytes.Length,
                    (nint)(&foundIndex)
                );
                if (status == StatusCode.InvalidArgument)
                {
                    index = -1;
                    return false;
                }
                ThrowIfFailed(status, "failed to find compute shader kernel");
            }
        }
        index = foundIndex;
        return true;
    }

    /// <summary>Set a scalar float uniform parameter by name.</summary>
    public void SetFloat(string name, float value)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        ulong handle = Handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_float(handle, (nint)ptr, bytes.Length, value),
                    "failed to set compute shader float parameter"
                );
            }
        }
    }

    /// <summary>Set a scalar int uniform parameter by name.</summary>
    public void SetInt(string name, int value)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        ulong handle = Handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_int(handle, (nint)ptr, bytes.Length, value),
                    "failed to set compute shader int parameter"
                );
            }
        }
    }

    /// <summary>Set a vec4 uniform parameter by name.</summary>
    public void SetVector(string name, Vector4 value)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        ulong handle = Handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_vector(
                        handle,
                        (nint)ptr,
                        bytes.Length,
                        value.X,
                        value.Y,
                        value.Z,
                        value.W
                    ),
                    "failed to set compute shader vector parameter"
                );
            }
        }
    }

    /// <summary>Bind a compute buffer to the shader by name.</summary>
    public void SetBuffer(string name, ComputeBuffer buffer)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        ArgumentNullException.ThrowIfNull(buffer);
        ulong handle = Handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_buffer(handle, (nint)ptr, bytes.Length, buffer.Handle),
                    "failed to bind compute shader buffer"
                );
            }
        }
    }

    /// <summary>Bind a sampled texture reference to the shader by name.</summary>
    public void SetTexture(string name, TextureRef texture)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        ulong handle = Handle;
        FfiTextureRef ffi = texture.ToFfi();
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_texture(handle, (nint)ptr, bytes.Length, (nint)(&ffi)),
                    "failed to bind compute shader texture"
                );
            }
        }
    }

    /// <summary>Bind an owned render texture to a write-only storage texture binding by name.</summary>
    public void SetStorageTexture(string name, RuntimeRenderTexture texture)
    {
        ThrowIfDisposed();
        var bytes = GetNameBytes(name, nameof(name));
        ArgumentNullException.ThrowIfNull(texture);
        ulong handle = Handle;
        ulong runtimeRenderTextureHandle = texture.Handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_storage_texture(
                        handle,
                        (nint)ptr,
                        bytes.Length,
                        runtimeRenderTextureHandle
                    ),
                    "failed to bind compute shader storage texture"
                );
            }
        }
    }

    /// <summary>
    /// Dispatch a compute shader kernel.
    /// </summary>
    /// <param name="kernelIndex">Index from FindKernel.</param>
    /// <param name="threadGroupsX">Number of workgroups in X.</param>
    /// <param name="threadGroupsY">Number of workgroups in Y.</param>
    /// <param name="threadGroupsZ">Number of workgroups in Z.</param>
    public void Dispatch(int kernelIndex, int threadGroupsX, int threadGroupsY, int threadGroupsZ)
    {
        ThrowIfDisposed();
        RequireKernelIndex(kernelIndex);
        if (threadGroupsX <= 0)
            throw new ArgumentOutOfRangeException(
                nameof(threadGroupsX),
                threadGroupsX,
                "Thread group count must be positive."
            );
        if (threadGroupsY <= 0)
            throw new ArgumentOutOfRangeException(
                nameof(threadGroupsY),
                threadGroupsY,
                "Thread group count must be positive."
            );
        if (threadGroupsZ <= 0)
            throw new ArgumentOutOfRangeException(
                nameof(threadGroupsZ),
                threadGroupsZ,
                "Thread group count must be positive."
            );
        ulong handle = Handle;
        ThrowIfFailed(
            NativeMethods.acacia_compute_shader_dispatch(
                handle,
                kernelIndex,
                threadGroupsX,
                threadGroupsY,
                threadGroupsZ
            ),
            "failed to dispatch compute shader"
        );
    }

    /// <summary>
    /// Dispatch a compute shader kernel with workgroup counts the GPU reads when the dispatch runs:
    /// three <see cref="uint"/> values, X, Y and Z, at <paramref name="argsOffset"/> bytes into
    /// <paramref name="argsBuffer"/>.
    /// </summary>
    /// <param name="kernelIndex">Index from FindKernel.</param>
    /// <param name="argsBuffer">A buffer of type <see cref="ComputeBufferType.IndirectArguments"/>.</param>
    /// <param name="argsOffset">Byte offset of the counts, a multiple of 4.</param>
    public void DispatchIndirect(int kernelIndex, ComputeBuffer argsBuffer, uint argsOffset = 0)
    {
        ThrowIfDisposed();
        RequireKernelIndex(kernelIndex);
        ArgumentNullException.ThrowIfNull(argsBuffer);
        if (argsBuffer.BufferType != ComputeBufferType.IndirectArguments)
            throw new ArgumentException(
                "Indirect dispatch reads its workgroup counts from an IndirectArguments buffer.",
                nameof(argsBuffer)
            );
        if (argsOffset % sizeof(uint) != 0)
            throw new ArgumentOutOfRangeException(
                nameof(argsOffset),
                argsOffset,
                "Indirect arguments offset must be a multiple of 4."
            );
        if ((ulong)argsOffset + IndirectArgumentsSize > (ulong)argsBuffer.ByteLength)
            throw new ArgumentOutOfRangeException(
                nameof(argsOffset),
                argsOffset,
                $"Three workgroup counts at this offset do not fit in a {argsBuffer.ByteLength}-byte buffer."
            );
        ulong handle = Handle;
        ThrowIfFailed(
            NativeMethods.acacia_compute_shader_dispatch_indirect(handle, kernelIndex, argsBuffer.Handle, argsOffset),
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

    private static void RequireKernelIndex(int kernelIndex)
    {
        if (kernelIndex < 0)
            throw new ArgumentOutOfRangeException(
                nameof(kernelIndex),
                kernelIndex,
                "Kernel index must be non-negative."
            );
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static byte[] GetNameBytes(string name, string paramName) =>
        RuntimeReferenceGuards.GetUtf8Bytes(name, paramName);
}
