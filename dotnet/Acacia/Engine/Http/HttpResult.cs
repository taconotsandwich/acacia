#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;

namespace Acacia.Engine.Http;

public sealed class HttpResult
{
    private static readonly IReadOnlyDictionary<string, IReadOnlyList<string>> s_emptyHeaders = new ReadOnlyDictionary<
        string,
        IReadOnlyList<string>
    >(new Dictionary<string, IReadOnlyList<string>>());

    public HttpResult(
        int statusCode,
        ReadOnlyMemory<byte> body = default,
        IReadOnlyDictionary<string, IReadOnlyList<string>>? headers = null
    )
    {
        if (statusCode is < 200 or > 599)
            throw new ArgumentOutOfRangeException(
                nameof(statusCode),
                "A final HTTP response status code must be between 200 and 599."
            );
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
        IReadOnlyDictionary<string, IReadOnlyList<string>>? headers
    )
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
            throw new ArgumentException($"HTTP header '{name}' is owned by the server transport.", nameof(name));
        }
        foreach (char character in value)
        {
            if (character is < ' ' and not '\t' || character == '\u007f' || char.IsSurrogate(character))
                throw new ArgumentException("HTTP header value contains invalid characters.", nameof(value));
        }
    }

    private static bool IsHeaderNameCharacter(char character)
    {
        if (character is >= '0' and <= '9' or >= 'A' and <= 'Z' or >= 'a' and <= 'z')
        {
            return true;
        }
        return character
            is '!'
                or '#'
                or '$'
                or '%'
                or '&'
                or '\''
                or '*'
                or '+'
                or '-'
                or '.'
                or '^'
                or '_'
                or '`'
                or '|'
                or '~';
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
#endif
