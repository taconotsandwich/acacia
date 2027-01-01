namespace Acacia.Engine.Navigation3D;

/// <summary>Thrown when the engine refuses a call on an off-mesh link.</summary>
public sealed class OffMeshLinkException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public OffMeshLinkError Error { get; }

    internal OffMeshLinkException(OffMeshLinkError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead or StatusCode.ComponentNotFound => new OffMeshLinkException(
                OffMeshLinkError.MissingLink,
                message
            ),
            _ => new InvalidOperationException(message),
        };
}
