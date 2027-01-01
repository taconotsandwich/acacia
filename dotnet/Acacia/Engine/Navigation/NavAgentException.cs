namespace Acacia.Engine.Navigation;

/// <summary>Thrown when the engine refuses a call on a navmesh agent.</summary>
public sealed class NavAgentException : InvalidOperationException
{
    /// <summary>Why the engine refused the call.</summary>
    public NavAgentError Error { get; }

    internal NavAgentException(NavAgentError error, string message)
        : base(message)
    {
        Error = error;
    }

    /// <summary>The exception for a native <paramref name="status"/> that is not success.</summary>
    internal static InvalidOperationException From(StatusCode status, string message) =>
        status switch
        {
            StatusCode.EntityDead or StatusCode.ComponentNotFound => new NavAgentException(
                NavAgentError.MissingAgent,
                message
            ),
            StatusCode.NotReady => new NavAgentException(NavAgentError.WorldInUse, message),
            _ => new InvalidOperationException(message),
        };
}
