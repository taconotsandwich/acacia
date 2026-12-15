#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Text;

namespace Acacia.Engine.Http;

internal sealed record NativeHttpCompletion(
    ulong Generation,
    ulong RequestId,
    ushort StatusCode,
    byte[] Body,
    IReadOnlyList<KeyValuePair<string, string>> Headers)
{
    internal static long EstimateBytes(HttpBackendResponse response)
    {
        long bytes = response.Body.Length + 12L;
        foreach ((string name, IReadOnlyList<string> values) in response.Headers)
        {
            int nameBytes = Encoding.UTF8.GetByteCount(name);
            foreach (string value in values)
            {
                bytes = checked(bytes + 8 + nameBytes + Encoding.UTF8.GetByteCount(value));
            }
        }
        return bytes;
    }

    internal long EstimatedBytes
    {
        get
        {
            long bytes = Body.Length + 12L;
            foreach (KeyValuePair<string, string> header in Headers)
            {
                bytes = checked(
                    bytes
                    + 8
                    + Encoding.UTF8.GetByteCount(header.Key)
                    + Encoding.UTF8.GetByteCount(header.Value));
            }
            return bytes;
        }
    }

    internal static NativeHttpCompletion Create(
        ulong generation,
        ulong requestId,
        HttpBackendResponse response)
    {
        var headers = new List<KeyValuePair<string, string>>();
        foreach ((string name, IReadOnlyList<string> values) in response.Headers)
        {
            foreach (string value in values)
                headers.Add(new KeyValuePair<string, string>(name, value));
        }
        return new NativeHttpCompletion(
            generation,
            requestId,
            checked((ushort)response.StatusCode),
            response.Body.ToArray(),
            headers.AsReadOnly());
    }

    internal static NativeHttpCompletion Error(ulong generation, ulong requestId, ushort statusCode) =>
        new(generation, requestId, statusCode, Array.Empty<byte>(), Array.Empty<KeyValuePair<string, string>>());
}
#endif
