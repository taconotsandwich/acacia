#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal delegate ValueTask<HttpResult> HttpHandler(HttpContext context);
#endif
