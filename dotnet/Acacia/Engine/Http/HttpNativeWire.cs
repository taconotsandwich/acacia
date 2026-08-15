#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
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

internal static class HttpNativeWire
{
    private const ushort HttpNativeWireV1 = 1;
    private static ReadOnlySpan<byte> HttpRequestV1Magic => "AHRQ"u8;
    private static ReadOnlySpan<byte> HttpResponseV1Magic => "AHRS"u8;

    internal static HttpBackendRequest DecodeRequest(
        ReadOnlySpan<byte> frame,
        ulong expectedGeneration,
        ulong expectedRequestId,
        HttpServerOptions options)
    {
        var reader = new HttpNativeFrameReader(frame);
        if (!reader.ReadBytes(4).SequenceEqual(HttpRequestV1Magic))
            throw new InvalidDataException("Invalid native HTTP request frame magic.");
        if (reader.ReadUInt16() != HttpNativeWireV1)
            throw new InvalidDataException("Unsupported native HTTP request frame version.");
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
        if (headerCount > options.MaxRequestHeaders
            || targetLength > options.MaxRequestTargetBytes
            || bodyLength > options.MaxRequestBodyBytes)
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
            StringComparer.OrdinalIgnoreCase);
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
            remainingTimeoutMilliseconds);
    }

    internal static byte[] EncodeResponseHeaders(
        IReadOnlyList<KeyValuePair<string, string>> headers)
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
        HttpResponseV1Magic.CopyTo(frame);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(4), HttpNativeWireV1);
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

internal ref struct HttpNativeFrameReader
{
    private readonly ReadOnlySpan<byte> _frame;
    private int _offset;

    internal HttpNativeFrameReader(ReadOnlySpan<byte> frame)
    {
        _frame = frame;
        _offset = 0;
    }

    internal bool IsEmpty => _offset == _frame.Length;

    internal byte ReadByte() => ReadBytes(1)[0];

    internal ushort ReadUInt16() => BinaryPrimitives.ReadUInt16LittleEndian(ReadBytes(2));

    internal uint ReadUInt32() => BinaryPrimitives.ReadUInt32LittleEndian(ReadBytes(4));

    internal ulong ReadUInt64() => BinaryPrimitives.ReadUInt64LittleEndian(ReadBytes(8));

    internal int ReadLength()
    {
        uint value = ReadUInt32();
        if (value > int.MaxValue)
            throw new InvalidDataException("Native HTTP frame length exceeds managed addressable memory.");
        return (int)value;
    }

    internal string ReadUtf8(int length) =>
        RuntimeReferenceGuards.StrictUtf8.GetString(ReadBytes(length));

    internal ReadOnlySpan<byte> ReadBytes(int length)
    {
        if (length < 0 || length > _frame.Length - _offset)
            throw new InvalidDataException("Native HTTP frame is truncated.");
        ReadOnlySpan<byte> result = _frame.Slice(_offset, length);
        _offset += length;
        return result;
    }
}
#endif
