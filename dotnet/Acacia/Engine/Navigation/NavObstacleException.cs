namespace Acacia.Engine.Navigation;

/// <summary>Thrown when the engine refuses a call on a navmesh obstacle.</summary>
public sealed class NavObstacleException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public NavObstacleError Error { get; }

    internal NavObstacleException(NavObstacleError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead or StatusCode.ComponentNotFound => new NavObstacleException(
                NavObstacleError.MissingObstacle,
                message
            ),
            _ => new InvalidOperationException(message),
        };
}
