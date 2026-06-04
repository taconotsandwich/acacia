#nullable enable
using System;
using System.Numerics;
using System.Text;

namespace Acacia.Engine;

/// <summary>
/// Loads and dispatches WGSL compute shader kernels on the GPU.
/// </summary>
public sealed class ComputeShader : IDisposable
{
    private ulong _handle;
    private bool _disposed;
    private readonly bool _ownsHandle;

    /// <summary>
    /// Load a compute shader from WGSL source string.
    /// </summary>
    public static ComputeShader Load(string source)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (source.Length == 0)
            throw new ArgumentException("Compute shader source must not be empty.", nameof(source));
        var bytes = Encoding.UTF8.GetBytes(source);
        ulong handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_compute_shader_load(
                    (nint)ptr, bytes.Length, (nint)(&handle));
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("failed to load ComputeShader", status));
            }
        }
        return new ComputeShader(handle);
    }

    private ComputeShader(ulong handle, bool ownsHandle = true)
    {
        if (handle == 0)
            throw new ArgumentException("ComputeShader handle must be non-zero.", nameof(handle));
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    internal static ComputeShader WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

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
        ValidateName(name, nameof(name));
        var bytes = Encoding.UTF8.GetBytes(name);
        int foundIndex;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_compute_shader_find_kernel(
                    _handle, (nint)ptr, bytes.Length, (nint)(&foundIndex));
                if (status != StatusCode.Ok)
                {
                    index = -1;
                    return false;
                }
            }
        }
        index = foundIndex;
        return true;
    }

    /// <summary>Set a scalar float uniform parameter by name.</summary>
    public void SetFloat(string name, float value)
    {
        ThrowIfDisposed();
        ValidateName(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        var bytes = Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_float(_handle, (nint)ptr, bytes.Length, value),
                    "failed to set compute shader float parameter");
            }
        }
    }

    /// <summary>Set a scalar int uniform parameter by name.</summary>
    public void SetInt(string name, int value)
    {
        ThrowIfDisposed();
        ValidateName(name, nameof(name));
        var bytes = Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_int(_handle, (nint)ptr, bytes.Length, value),
                    "failed to set compute shader int parameter");
            }
        }
    }

    /// <summary>Set a vec4 uniform parameter by name.</summary>
    public void SetVector(string name, Vector4 value)
    {
        ThrowIfDisposed();
        ValidateName(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        var bytes = Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_vector(
                        _handle, (nint)ptr, bytes.Length, value.X, value.Y, value.Z, value.W),
                    "failed to set compute shader vector parameter");
            }
        }
    }

    /// <summary>Bind a compute buffer to the shader by name.</summary>
    public void SetBuffer(string name, ComputeBuffer buffer)
    {
        ThrowIfDisposed();
        ValidateName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(buffer);
        var bytes = Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_buffer(
                        _handle, (nint)ptr, bytes.Length, buffer.Handle),
                    "failed to bind compute shader buffer");
            }
        }
    }

    /// <summary>Bind a texture to the shader by name.</summary>
    public void SetTexture(string name, Texture2D texture)
    {
        ThrowIfDisposed();
        ValidateName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(texture);
        var bytes = Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_shader_set_texture(
                        _handle, (nint)ptr, bytes.Length, texture.Handle),
                    "failed to bind compute shader texture");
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
        if (kernelIndex < 0)
            throw new ArgumentOutOfRangeException(nameof(kernelIndex), kernelIndex, "Kernel index must be non-negative.");
        if (threadGroupsX <= 0)
            throw new ArgumentOutOfRangeException(nameof(threadGroupsX), threadGroupsX, "Thread group count must be positive.");
        if (threadGroupsY <= 0)
            throw new ArgumentOutOfRangeException(nameof(threadGroupsY), threadGroupsY, "Thread group count must be positive.");
        if (threadGroupsZ <= 0)
            throw new ArgumentOutOfRangeException(nameof(threadGroupsZ), threadGroupsZ, "Thread group count must be positive.");
        ThrowIfFailed(
            NativeMethods.acacia_compute_shader_dispatch(
                _handle, kernelIndex, threadGroupsX, threadGroupsY, threadGroupsZ),
            "failed to dispatch compute shader");
    }

    /// <summary>Release the compute shader resources.</summary>
    public void Dispose()
    {
        if (!_disposed)
        {
            if (_ownsHandle && _handle != 0)
                NativeMethods.acacia_compute_shader_destroy(_handle);
            _handle = 0;
            _disposed = true;
        }
        GC.SuppressFinalize(this);
    }

    ~ComputeShader()
    {
        if (!_disposed)
        {
            if (_ownsHandle && _handle != 0)
                NativeMethods.acacia_compute_shader_destroy(_handle);
            _disposed = true;
        }
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(ComputeShader));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void ValidateName(string name, string paramName)
    {
        ArgumentNullException.ThrowIfNull(name, paramName);
        if (name.Length == 0)
            throw new ArgumentException($"{paramName} must not be empty.", paramName);
    }
}
