#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;

namespace Acacia.Engine.Http;

public sealed class ServerHttpRequest
{
    private static readonly IReadOnlyDictionary<string, IReadOnlyList<string>> s_emptyValues = new ReadOnlyDictionary<
        string,
        IReadOnlyList<string>
    >(new Dictionary<string, IReadOnlyList<string>>());

    internal ServerHttpRequest(HttpBackendRequest request)
    {
        Method = new HttpMethod(request.Method);
        Path = request.Path;
        QueryString = request.QueryString;
        Headers = CopyValues(request.Headers, StringComparer.OrdinalIgnoreCase);
        Query = ParseQuery(request.QueryString);
        Body = request.Body;
        RemoteAddress = request.RemoteAddress;
    }

    public HttpMethod Method { get; }
    public string Path { get; }
    public string QueryString { get; }
    public IReadOnlyDictionary<string, IReadOnlyList<string>> Headers { get; }
    public IReadOnlyDictionary<string, IReadOnlyList<string>> Query { get; }
    public ReadOnlyMemory<byte> Body { get; }
    public string? RemoteAddress { get; }

    public bool TryGetHeader(string name, out IReadOnlyList<string>? values)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            values = null;
            return false;
        }
        return Headers.TryGetValue(name, out values);
    }

    public bool TryGetQuery(string name, out IReadOnlyList<string>? values)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            values = null;
            return false;
        }
        return Query.TryGetValue(name, out values);
    }

    private static IReadOnlyDictionary<string, IReadOnlyList<string>> CopyValues(
        IReadOnlyDictionary<string, IReadOnlyList<string>> values,
        IEqualityComparer<string> comparer
    )
    {
        if (values.Count == 0)
            return s_emptyValues;

        var copy = new Dictionary<string, IReadOnlyList<string>>(values.Count, comparer);
        foreach ((string name, IReadOnlyList<string> entries) in values)
        {
            if (string.IsNullOrWhiteSpace(name))
                continue;
            copy[name] = Array.AsReadOnly(entries.ToArray());
        }
        return new ReadOnlyDictionary<string, IReadOnlyList<string>>(copy);
    }

    private static IReadOnlyDictionary<string, IReadOnlyList<string>> ParseQuery(string queryString)
    {
        if (string.IsNullOrEmpty(queryString) || queryString == "?")
            return s_emptyValues;

        string query = queryString[0] == '?' ? queryString[1..] : queryString;
        var values = new Dictionary<string, List<string>>(StringComparer.Ordinal);
        foreach (string pair in query.Split('&', StringSplitOptions.RemoveEmptyEntries))
        {
            int separator = pair.IndexOf('=');
            string encodedName = separator < 0 ? pair : pair[..separator];
            string encodedValue = separator < 0 ? "" : pair[(separator + 1)..];
            string name = DecodeQueryComponent(encodedName);
            string value = DecodeQueryComponent(encodedValue);
            if (!values.TryGetValue(name, out List<string>? entries))
            {
                entries = new List<string>();
                values.Add(name, entries);
            }
            entries.Add(value);
        }

        if (values.Count == 0)
            return s_emptyValues;

        var result = new Dictionary<string, IReadOnlyList<string>>(values.Count, StringComparer.Ordinal);
        foreach ((string name, List<string> entries) in values)
            result.Add(name, entries.AsReadOnly());
        return new ReadOnlyDictionary<string, IReadOnlyList<string>>(result);
    }

    private static string DecodeQueryComponent(string value)
    {
        return HttpRoutePattern.DecodeSegment(value.Replace('+', ' '));
    }
}
#endif
