#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;
using System.Text;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public sealed class HttpResult
{
    private static readonly IReadOnlyDictionary<string, IReadOnlyList<string>> s_emptyHeaders =
        new ReadOnlyDictionary<string, IReadOnlyList<string>>(
            new Dictionary<string, IReadOnlyList<string>>());

    public HttpResult(
        int statusCode,
        ReadOnlyMemory<byte> body = default,
        IReadOnlyDictionary<string, IReadOnlyList<string>>? headers = null)
    {
        if (statusCode is < 200 or > 599)
            throw new ArgumentOutOfRangeException(
                nameof(statusCode),
                "A final HTTP response status code must be between 200 and 599.");
        if (statusCode is 204 or 304 && !body.IsEmpty)
            throw new ArgumentException($"HTTP status {statusCode} cannot carry a response body.", nameof(body));

        StatusCode = statusCode;
        Body = body;
        Headers = CopyHeaders(headers);
    }

    public int StatusCode { get; }
    public ReadOnlyMemory<byte> Body { get; }
    public IReadOnlyDictionary<string, IReadOnlyList<string>> Headers { get; }

    public HttpResult WithHeader(string name, string value)
    {
        ValidateHeader(name, value);
        var headers = MutableHeaders();
        headers[name] = new List<string> { value };
        return new HttpResult(StatusCode, Body, headers);
    }

    public HttpResult AppendHeader(string name, string value)
    {
        ValidateHeader(name, value);
        var headers = MutableHeaders();
        if (!headers.TryGetValue(name, out IReadOnlyList<string>? existing))
        {
            existing = new List<string>();
            headers.Add(name, existing);
        }
        var values = (List<string>)existing;
        values.Add(value);
        return new HttpResult(StatusCode, Body, headers);
    }

    private Dictionary<string, IReadOnlyList<string>> MutableHeaders()
    {
        var headers = new Dictionary<string, IReadOnlyList<string>>(Headers.Count, StringComparer.OrdinalIgnoreCase);
        foreach ((string name, IReadOnlyList<string> values) in Headers)
            headers.Add(name, new List<string>(values));
        return headers;
    }

    private static IReadOnlyDictionary<string, IReadOnlyList<string>> CopyHeaders(
        IReadOnlyDictionary<string, IReadOnlyList<string>>? headers)
    {
        if (headers is null || headers.Count == 0)
            return s_emptyHeaders;

        var copy = new Dictionary<string, IReadOnlyList<string>>(headers.Count, StringComparer.OrdinalIgnoreCase);
        foreach ((string name, IReadOnlyList<string> values) in headers)
        {
            if (values.Count == 0)
                throw new ArgumentException($"HTTP header '{name}' must contain at least one value.", nameof(headers));
            var valueCopy = new string[values.Count];
            for (int index = 0; index < values.Count; index++)
            {
                string value = values[index];
                ValidateHeader(name, value);
                valueCopy[index] = value;
            }
            copy.Add(name, Array.AsReadOnly(valueCopy));
        }
        return new ReadOnlyDictionary<string, IReadOnlyList<string>>(copy);
    }

    private static void ValidateHeader(string name, string value)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("HTTP header name must not be empty.", nameof(name));
        foreach (char character in name)
        {
            if (!IsHeaderNameCharacter(character))
                throw new ArgumentException("HTTP header name contains invalid characters.", nameof(name));
        }
        if (IsTransportOwnedHeader(name))
        {
            throw new ArgumentException(
                $"HTTP header '{name}' is owned by the server transport.",
                nameof(name));
        }
        foreach (char character in value)
        {
            if (character is < ' ' and not '\t'
                || character == '\u007f'
                || char.IsSurrogate(character))
                throw new ArgumentException("HTTP header value contains invalid characters.", nameof(value));
        }
    }

    private static bool IsHeaderNameCharacter(char character)
    {
        if (character is >= '0' and <= '9'
            or >= 'A' and <= 'Z'
            or >= 'a' and <= 'z')
        {
            return true;
        }
        return character is '!' or '#' or '$' or '%' or '&' or '\'' or '*'
            or '+' or '-' or '.' or '^' or '_' or '`' or '|' or '~';
    }

    private static bool IsTransportOwnedHeader(string name)
    {
        return name.Equals("Connection", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Content-Length", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Keep-Alive", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Proxy-Authenticate", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Proxy-Authorization", StringComparison.OrdinalIgnoreCase)
            || name.Equals("TE", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Trailer", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Transfer-Encoding", StringComparison.OrdinalIgnoreCase)
            || name.Equals("Upgrade", StringComparison.OrdinalIgnoreCase);
    }
}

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
