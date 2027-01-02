#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>A 3D navmesh bake failed.</summary>
public sealed class BakeException3D : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the bake failed.</summary>
    public BakeError3D Error { get; }

    private BakeException3D(BakeError3D error, string message)
        : base(message) => Error = error;

    /// <summary>Throw what a native bake call failed with.</summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw Last(NativeErrors.Describe(message, status));
    }

    /// <summary>
    /// What the last native bake call failed with: a <see cref="BakeException3D"/> for a reason
    /// <see cref="BakeError3D"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static InvalidOperationException Last(string message)
    {
        byte error = NativeMethods.acacia_nav3d_bake_last_error();
        return error == NoError
            ? new InvalidOperationException(message)
            : new BakeException3D((BakeError3D)error, message);
    }
}
