#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Exception thrown when an <see cref="InstancedMeshRenderer"/> operation fails validation.</summary>
public sealed class InstancedMeshException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>The typed validation failure reported by the engine.</summary>
    public InstancedMeshError Error { get; }

    internal InstancedMeshException(InstancedMeshError error, string message)
        : base(message)
    {
        Error = error;
    }

    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;

        byte errorOrdinal = NativeMethods.acacia_instanced_mesh_renderer_last_error();
        string detail = NativeErrors.Describe(message, status);
        if (errorOrdinal != NoError && Enum.IsDefined((InstancedMeshError)errorOrdinal))
            throw new InstancedMeshException((InstancedMeshError)errorOrdinal, detail);

        throw new InvalidOperationException(detail);
    }
}
