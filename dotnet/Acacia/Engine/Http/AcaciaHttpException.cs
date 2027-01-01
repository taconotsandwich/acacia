#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Net;

namespace Acacia.Engine.Http;

public sealed class AcaciaHttpException : InvalidOperationException
{
    internal AcaciaHttpException(
        AcaciaHttpError error,
        string message,
        HttpStatusCode? statusCode = null,
        Exception? innerException = null
    )
        : base(message, innerException)
    {
        Error = error;
        StatusCode = statusCode;
    }

    public AcaciaHttpError Error { get; }
    public HttpStatusCode? StatusCode { get; }
}
#endif
