#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;
using System.Text;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public static class HttpResults
{
    private static readonly IReadOnlyDictionary<string, IReadOnlyList<string>> s_jsonHeaders = Headers(
        "Content-Type",
        "application/json; charset=utf-8");

    public static HttpResult Status(int statusCode) => new(statusCode);

    public static HttpResult Ok() => new(200);

    public static HttpResult NoContent() => new(204);

    public static HttpResult Text(
        string text,
        int statusCode = 200,
        string contentType = "text/plain; charset=utf-8")
    {
        ArgumentNullException.ThrowIfNull(text);
        if (string.IsNullOrWhiteSpace(contentType))
            throw new ArgumentException("Content type must not be empty.", nameof(contentType));
        return new HttpResult(statusCode, Encoding.UTF8.GetBytes(text), Headers("Content-Type", contentType));
    }

    public static HttpResult Bytes(
        ReadOnlyMemory<byte> body,
        string contentType = "application/octet-stream",
        int statusCode = 200)
    {
        if (string.IsNullOrWhiteSpace(contentType))
            throw new ArgumentException("Content type must not be empty.", nameof(contentType));
        return new HttpResult(statusCode, body, Headers("Content-Type", contentType));
    }

    public static HttpResult Json<T>(T value, int statusCode = 200)
    {
        return Json(value, HttpTypeRegistry.Get<T>(), statusCode);
    }

    public static HttpResult Json<T>(
        T value,
        JsonTypeInfo<T> typeInfo,
        int statusCode = 200)
    {
        ArgumentNullException.ThrowIfNull(typeInfo);
        return new HttpResult(statusCode, HttpTypeRegistry.Serialize(value, typeInfo), s_jsonHeaders);
    }

    public static HttpResult BadRequest(string? message = null) => Error(400, message);

    public static HttpResult Unauthorized(string? message = null) => Error(401, message);

    public static HttpResult Forbidden(string? message = null) => Error(403, message);

    public static HttpResult NotFound(string? message = null) => Error(404, message);

    public static HttpResult Conflict(string? message = null) => Error(409, message);

    public static HttpResult TooManyRequests(string? message = null) => Error(429, message);

    public static HttpResult InternalServerError(string? message = null) => Error(500, message);

    public static HttpResult ServiceUnavailable(string? message = null) => Error(503, message);

    public static HttpResult Redirect(string location, bool permanent = false)
    {
        if (string.IsNullOrWhiteSpace(location))
            throw new ArgumentException("Redirect location must not be empty.", nameof(location));
        return new HttpResult(permanent ? 308 : 307, headers: Headers("Location", location));
    }

    private static HttpResult Error(int statusCode, string? message)
    {
        return message is null ? new HttpResult(statusCode) : Text(message, statusCode);
    }

    private static IReadOnlyDictionary<string, IReadOnlyList<string>> Headers(string name, string value)
    {
        return new ReadOnlyDictionary<string, IReadOnlyList<string>>(
            new Dictionary<string, IReadOnlyList<string>>(StringComparer.OrdinalIgnoreCase)
            {
                [name] = Array.AsReadOnly(new[] { value }),
            });
    }
}
#endif
