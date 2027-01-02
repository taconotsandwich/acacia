#nullable enable

namespace Acacia.Engine.Navigation2D;

/// <summary>A 2D navmesh bake failed.</summary>
public sealed class BakeException2D : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the bake failed.</summary>
    public BakeError2D Error { get; }

    private BakeException2D(BakeError2D error, string message)
        : base(message) => Error = error;

    /// <summary>Throw what a native bake call failed with.</summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw Last(NativeErrors.Describe(message, status));
    }

    /// <summary>
    /// What the last native bake call failed with: a <see cref="BakeException2D"/> for a reason
    /// <see cref="BakeError2D"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static InvalidOperationException Last(string message)
    {
        byte error = NativeMethods.acacia_nav2d_bake_last_error();
        return error == NoError
            ? new InvalidOperationException(message)
            : new BakeException2D((BakeError2D)error, message);
    }
}
