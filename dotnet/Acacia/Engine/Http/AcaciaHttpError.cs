#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP

namespace Acacia.Engine.Http;

public enum AcaciaHttpError : byte
{
    Timeout,
    RequestTooLarge,
    ResponseTooLarge,
    InvalidJson,
    NonSuccessStatus,
}
#endif
