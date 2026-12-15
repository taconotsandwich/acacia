#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal readonly record struct HttpRouteSegment(string Value, HttpRouteSegmentKind Kind);
#endif
