#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>The engine refused a <see cref="RuntimeMesh"/> call or the geometry given to it.</summary>
public sealed class RuntimeMeshException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public RuntimeMeshError Error { get; }

    internal RuntimeMeshException(RuntimeMeshError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="RuntimeMeshException"/> for a reason
    /// <see cref="RuntimeMeshError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new RuntimeMeshException((RuntimeMeshError)error, message);
    }
}
