#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

public delegate ValueTask<HttpResult> HttpMiddleware(HttpContext context, HttpNext next);
#endif
