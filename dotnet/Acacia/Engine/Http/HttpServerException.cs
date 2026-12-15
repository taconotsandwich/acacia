#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

public sealed class HttpServerException : Exception
{
    internal HttpServerException(string operation, uint status, string? detail)
        : base(
            string.IsNullOrEmpty(detail)
                ? $"{operation} failed with native status {status}."
                : $"{operation} failed with native status {status}: {detail}"
        )
    {
        Status = status;
    }

    public uint Status { get; }
}
#endif
