#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

/// <summary>What an HTTP server refused or failed at.</summary>
public enum HttpServerError : byte
{
    /// <summary>The server is running, and the call needs a stopped one.</summary>
    AlreadyRunning,

    /// <summary>The server is not running, and the call needs a running one.</summary>
    NotRunning,

    /// <summary>A setting, a route or the launch value <c>http.listen</c> is not usable.</summary>
    InvalidConfig,

    /// <summary>A route has the method and shape of another one, or takes a path the server reserves.</summary>
    RouteConflict,

    /// <summary>The address could not be bound.</summary>
    BindFailed,

    /// <summary>The queue of requests, or of cancelled ones, is full.</summary>
    Backpressure,

    /// <summary>A handler's result breaks a limit or the form of an HTTP response.</summary>
    InvalidResponse,

    /// <summary>The request was answered, was cancelled, or belongs to an earlier run of the server.</summary>
    StaleRequest,

    /// <summary>No world is running, or the running one has no HTTP server.</summary>
    WorldUnavailable,

    /// <summary>The thread that serves requests failed.</summary>
    Runtime,
}
#endif
