#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Text;

namespace Acacia.Engine.Http;

internal sealed class HttpRoutePattern
{
    private HttpRoutePattern(string template, IReadOnlyList<HttpRouteSegment> segments)
    {
        Template = template;
        Segments = segments;
    }

    internal string Template { get; }
    internal IReadOnlyList<HttpRouteSegment> Segments { get; }

    internal static HttpRoutePattern Parse(string pattern)
    {
        string normalized = NormalizeRoutePath(pattern);
        if (normalized is "/health/live" or "/health/ready" or "/metrics")
            throw new ArgumentException($"HTTP route '{normalized}' is reserved by the server.", nameof(pattern));
        if (normalized == "/")
            return new HttpRoutePattern(normalized, Array.Empty<HttpRouteSegment>());

        string[] rawSegments = normalized[1..].Split('/');
        var segments = new List<HttpRouteSegment>(rawSegments.Length);
        var parameterNames = new HashSet<string>(StringComparer.Ordinal);

        for (int index = 0; index < rawSegments.Length; index++)
        {
            string raw = rawSegments[index];
            if (raw.StartsWith('{') || raw.EndsWith('}'))
            {
                if (!raw.StartsWith('{') || !raw.EndsWith('}') || raw.Length < 3)
                    throw new ArgumentException($"Invalid route segment '{raw}'.", nameof(pattern));

                string name = raw[1..^1];
                bool catchAll = name.StartsWith('*');
                if (catchAll)
                    name = name[1..];
                if (!IsParameterName(name))
                    throw new ArgumentException($"Invalid route parameter name '{name}'.", nameof(pattern));
                if (!parameterNames.Add(name))
                    throw new ArgumentException($"Route parameter '{name}' is duplicated.", nameof(pattern));
                if (catchAll && index != rawSegments.Length - 1)
                    throw new ArgumentException(
                        "A catch-all route parameter must be the final segment.",
                        nameof(pattern)
                    );
                segments.Add(
                    new HttpRouteSegment(
                        name,
                        catchAll ? HttpRouteSegmentKind.CatchAll : HttpRouteSegmentKind.Parameter
                    )
                );
                continue;
            }

            if (raw.Contains('{') || raw.Contains('}'))
                throw new ArgumentException($"Invalid route segment '{raw}'.", nameof(pattern));
            segments.Add(new HttpRouteSegment(DecodeSegment(raw), HttpRouteSegmentKind.Literal));
        }

        return new HttpRoutePattern(normalized, segments.AsReadOnly());
    }

    internal static string Combine(string prefix, string pattern)
    {
        string normalizedPrefix = string.IsNullOrEmpty(prefix) ? "" : NormalizeRoutePath(prefix);
        string normalizedPattern = NormalizeRoutePath(pattern);
        if (normalizedPrefix is "" or "/")
            return normalizedPattern;
        if (normalizedPattern == "/")
            return normalizedPrefix;
        return normalizedPrefix + normalizedPattern;
    }

    internal static string NormalizeRequestPath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            throw new ArgumentException("HTTP request path must not be empty.", nameof(path));
        if (!path.StartsWith('/'))
            throw new ArgumentException("HTTP request path must start with '/'.", nameof(path));
        if (path.Contains('?') || path.Contains('#'))
            throw new ArgumentException("HTTP request path must not include a query or fragment.", nameof(path));
        if (path.Contains("//", StringComparison.Ordinal))
            throw new ArgumentException("HTTP request path must not contain empty segments.", nameof(path));
        if (path.Length > 1 && path.EndsWith('/'))
            throw new ArgumentException("HTTP request path must not end with '/'.", nameof(path));
        return path;
    }

    internal static string NormalizeMethod(string method)
    {
        if (string.IsNullOrWhiteSpace(method))
            throw new ArgumentException("HTTP method must not be empty.", nameof(method));

        string normalized = method.Trim().ToUpperInvariant();
        foreach (char value in normalized)
        {
            if (!char.IsAsciiLetterOrDigit(value) && !"!#$%&'*+-.^_`|~".Contains(value))
                throw new ArgumentException("HTTP method contains invalid characters.", nameof(method));
        }
        return normalized;
    }

    private static string NormalizeRoutePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            throw new ArgumentException("HTTP route path must not be empty.", nameof(path));

        string normalized = path.Trim();
        if (normalized.Contains('?') || normalized.Contains('#'))
            throw new ArgumentException("HTTP route path must not include a query or fragment.", nameof(path));
        if (!normalized.StartsWith('/'))
            normalized = "/" + normalized;
        if (normalized.Contains("//", StringComparison.Ordinal))
            throw new ArgumentException("HTTP route path must not contain empty segments.", nameof(path));
        if (normalized.Length > 1 && normalized.EndsWith('/'))
            throw new ArgumentException("HTTP route path must not end with '/'.", nameof(path));
        return normalized;
    }

    private static bool IsParameterName(string value)
    {
        if (string.IsNullOrEmpty(value) || !(char.IsAsciiLetter(value[0]) || value[0] == '_'))
            return false;
        for (int index = 1; index < value.Length; index++)
        {
            if (!(char.IsAsciiLetterOrDigit(value[index]) || value[index] == '_'))
                return false;
        }
        return true;
    }

    internal static string DecodeSegment(string value)
    {
        byte[] input;
        try
        {
            input = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        }
        catch (EncoderFallbackException exception)
        {
            throw new ArgumentException("HTTP path segment is not valid UTF-8.", nameof(value), exception);
        }

        byte[] output = new byte[input.Length];
        int read = 0;
        int written = 0;
        while (read < input.Length)
        {
            if (input[read] != (byte)'%')
            {
                output[written++] = input[read++];
                continue;
            }
            if (
                read + 2 >= input.Length
                || !TryHex(input[read + 1], out byte high)
                || !TryHex(input[read + 2], out byte low)
            )
            {
                throw new ArgumentException("HTTP path segment contains an invalid percent escape.", nameof(value));
            }
            output[written++] = (byte)((high << 4) | low);
            read += 3;
        }

        try
        {
            return RuntimeReferenceGuards.StrictUtf8.GetString(output.AsSpan(0, written));
        }
        catch (DecoderFallbackException exception)
        {
            throw new ArgumentException("HTTP path segment does not decode to valid UTF-8.", nameof(value), exception);
        }
    }

    private static bool TryHex(byte value, out byte decoded)
    {
        if (value is >= (byte)'0' and <= (byte)'9')
        {
            decoded = (byte)(value - (byte)'0');
            return true;
        }
        if (value is >= (byte)'a' and <= (byte)'f')
        {
            decoded = (byte)(value - (byte)'a' + 10);
            return true;
        }
        if (value is >= (byte)'A' and <= (byte)'F')
        {
            decoded = (byte)(value - (byte)'A' + 10);
            return true;
        }
        decoded = 0;
        return false;
    }
}
#endif
