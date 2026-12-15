#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Buffers.Binary;
using System.Collections.ObjectModel;

namespace Acacia.Engine.Http;

internal static class HttpNativeWire
{
    internal const ushort Version = 0;
    private static ReadOnlySpan<byte> RequestMagic => "AHRQ"u8;
    private static ReadOnlySpan<byte> ResponseMagic => "AHRS"u8;

    internal static HttpBackendRequest DecodeRequest(
        ReadOnlySpan<byte> frame,
        ulong expectedGeneration,
        ulong expectedRequestId,
        HttpServerOptions options
    )
    {
        var reader = new HttpNativeFrameReader(frame);
        if (!reader.ReadBytes(4).SequenceEqual(RequestMagic))
            throw new InvalidDataException("Invalid native HTTP request frame magic.");
        ushort version = reader.ReadUInt16();
        if (version != Version)
            throw new InvalidDataException(
                $"Native HTTP request frame: unsupported version {version}; expected {Version}."
            );
        byte execution = reader.ReadByte();
        if (execution > 1 || reader.ReadByte() != 0)
            throw new InvalidDataException("Invalid native HTTP request frame flags.");

        ulong generation = reader.ReadUInt64();
        ulong requestId = reader.ReadUInt64();
        _ = reader.ReadUInt64();
        ulong remainingTimeoutMilliseconds = reader.ReadUInt64();
        if (generation != expectedGeneration || requestId != expectedRequestId)
            throw new InvalidDataException("Native HTTP request identity changed during copy.");

        int methodLength = reader.ReadLength();
        int targetLength = reader.ReadLength();
        int remoteLength = reader.ReadLength();
        int headerCount = reader.ReadLength();
        int parameterCount = reader.ReadLength();
        int bodyLength = reader.ReadLength();
        if (
            headerCount > options.MaxRequestHeaders
            || targetLength > options.MaxRequestTargetBytes
            || bodyLength > options.MaxRequestBodyBytes
        )
        {
            throw new InvalidDataException("Native HTTP request exceeds configured managed limits.");
        }

        string method = reader.ReadUtf8(methodLength);
        string target = reader.ReadUtf8(targetLength);
        string remote = reader.ReadUtf8(remoteLength);
        var mutableHeaders = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
        for (int index = 0; index < headerCount; index++)
        {
            int nameLength = reader.ReadLength();
            int valueLength = reader.ReadLength();
            string name = reader.ReadUtf8(nameLength);
            string value = reader.ReadUtf8(valueLength);
            if (!mutableHeaders.TryGetValue(name, out List<string>? values))
            {
                values = new List<string>();
                mutableHeaders.Add(name, values);
            }
            values.Add(value);
        }
        for (int index = 0; index < parameterCount; index++)
        {
            int nameLength = reader.ReadLength();
            int valueLength = reader.ReadLength();
            _ = reader.ReadUtf8(nameLength);
            _ = reader.ReadUtf8(valueLength);
        }

        byte[] body = reader.ReadBytes(bodyLength).ToArray();
        if (!reader.IsEmpty)
            throw new InvalidDataException("Native HTTP request frame has trailing bytes.");

        int queryIndex = target.IndexOf('?');
        string path = queryIndex < 0 ? target : target[..queryIndex];
        string queryString = queryIndex < 0 ? "" : target[queryIndex..];
        if (path.Length == 0 || path[0] != '/')
            throw new InvalidDataException("Native HTTP request target must contain an absolute path.");

        var headers = new Dictionary<string, IReadOnlyList<string>>(
            mutableHeaders.Count,
            StringComparer.OrdinalIgnoreCase
        );
        foreach ((string name, List<string> values) in mutableHeaders)
            headers.Add(name, Array.AsReadOnly(values.ToArray()));
        return new HttpBackendRequest(
            method,
            (HttpBackendExecution)execution,
            path,
            queryString,
            new ReadOnlyDictionary<string, IReadOnlyList<string>>(headers),
            body,
            remote.Length == 0 ? null : remote,
            remainingTimeoutMilliseconds
        );
    }

    internal static byte[] EncodeResponseHeaders(IReadOnlyList<KeyValuePair<string, string>> headers)
    {
        var encoded = new (byte[] Name, byte[] Value)[headers.Count];
        int length = 12;
        for (int index = 0; index < headers.Count; index++)
        {
            KeyValuePair<string, string> header = headers[index];
            byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(header.Key);
            byte[] value = RuntimeReferenceGuards.StrictUtf8.GetBytes(header.Value);
            encoded[index] = (name, value);
            length = checked(length + 8 + name.Length + value.Length);
        }

        byte[] frame = new byte[length];
        ResponseMagic.CopyTo(frame);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(4), Version);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(6), 0);
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(8), checked((uint)headers.Count));
        int offset = 12;
        foreach ((byte[] name, byte[] value) in encoded)
        {
            BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(offset), checked((uint)name.Length));
            BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(offset + 4), checked((uint)value.Length));
            offset += 8;
            name.CopyTo(frame, offset);
            offset += name.Length;
            value.CopyTo(frame, offset);
            offset += value.Length;
        }
        return frame;
    }
}
#endif
