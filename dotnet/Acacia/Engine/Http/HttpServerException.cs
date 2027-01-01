#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

/// <summary>An HTTP server refused a call, or failed at it.</summary>
public sealed class HttpServerException : InvalidOperationException
{
    internal HttpServerException(HttpServerError error, string message)
        : base(message) => Error = error;

    /// <summary>What the server refused or failed at.</summary>
    public HttpServerError Error { get; }
}
#endif
