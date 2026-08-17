#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Buffers.Binary;
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

internal sealed class JoinTicketKeySnapshot : IDisposable
{
    public JoinTicketKeySnapshot(uint keyId, byte[] secret)
    {
        KeyId = keyId;
        Secret = secret;
    }

    public uint KeyId { get; }
    public byte[] Secret { get; }

    public void Dispose()
    {
        CryptographicOperations.ZeroMemory(Secret);
        GC.SuppressFinalize(this);
    }

    ~JoinTicketKeySnapshot()
    {
        CryptographicOperations.ZeroMemory(Secret);
    }
}

internal static class JoinTicketWire
{
    private const uint Magic = 0x41434A54;
    private const byte TicketV1 = 1;
    private const int TagSize = 32;
    private const int PrefixSize = 61;
    internal const int MinimumTicketBytes = PrefixSize + TagSize;
    internal const int MaxTicketBytes = 4096;
    internal const int MaxAudienceBytes = 128;
    internal const int MaxClaimsBytes = 2048;
    internal const int MaxReplayCapacity = 65536;
    private const long MaxLifetimeSeconds = 300;
    private const long MaxClockSkewSeconds = 30;

    public static byte[] Create(
        uint keyId,
        ReadOnlySpan<byte> key,
        long issuedAt,
        long expiresAt,
        Guid subject,
        ReadOnlySpan<byte> audience,
        ReadOnlySpan<byte> claims)
    {
        Span<byte> nonce = stackalloc byte[16];
        RandomNumberGenerator.Fill(nonce);
        return Create(
            keyId,
            key,
            issuedAt,
            expiresAt,
            nonce,
            subject,
            audience,
            claims);
    }

    internal static byte[] Create(
        uint keyId,
        ReadOnlySpan<byte> key,
        long issuedAt,
        long expiresAt,
        ReadOnlySpan<byte> nonce,
        Guid subject,
        ReadOnlySpan<byte> audience,
        ReadOnlySpan<byte> claims)
    {
        if (nonce.Length != 16)
            throw new ArgumentException("Join-ticket nonce must be exactly 16 bytes.", nameof(nonce));
        int unsignedLength = checked(PrefixSize + audience.Length + claims.Length);
        byte[] ticket = new byte[checked(unsignedLength + TagSize)];
        Span<byte> destination = ticket;
        BinaryPrimitives.WriteUInt32BigEndian(destination[..4], Magic);
        destination[4] = TicketV1;
        BinaryPrimitives.WriteUInt32BigEndian(destination.Slice(5, 4), keyId);
        BinaryPrimitives.WriteUInt64BigEndian(destination.Slice(9, 8), checked((ulong)issuedAt));
        BinaryPrimitives.WriteUInt64BigEndian(destination.Slice(17, 8), checked((ulong)expiresAt));
        nonce.CopyTo(destination.Slice(25, 16));
        if (!subject.TryWriteBytes(destination.Slice(41, 16), bigEndian: true, out int subjectBytes)
            || subjectBytes != 16)
        {
            throw new InvalidOperationException("Failed to encode join-ticket subject.");
        }
        BinaryPrimitives.WriteUInt16BigEndian(destination.Slice(57, 2), checked((ushort)audience.Length));
        BinaryPrimitives.WriteUInt16BigEndian(destination.Slice(59, 2), checked((ushort)claims.Length));
        audience.CopyTo(destination.Slice(PrefixSize, audience.Length));
        claims.CopyTo(destination.Slice(PrefixSize + audience.Length, claims.Length));
        byte[] keyCopy = key.ToArray();
        try
        {
            using var hmac = new HMACSHA256(keyCopy);
            if (!hmac.TryComputeHash(destination[..unsignedLength], destination.Slice(unsignedLength, TagSize), out int written)
                || written != TagSize)
            {
                CryptographicOperations.ZeroMemory(ticket);
                throw new CryptographicException("Failed to sign join ticket.");
            }
        }
        finally
        {
            CryptographicOperations.ZeroMemory(keyCopy);
        }
        return ticket;
    }

    public static bool TryVerify(
        ReadOnlySpan<byte> ticket,
        uint expectedKeyId,
        ReadOnlySpan<byte> key,
        ReadOnlySpan<byte> expectedAudience,
        long now,
        long clockSkewSeconds,
        long maxLifetimeSeconds,
        out ParsedJoinTicket parsed)
    {
        parsed = default;
        if (ticket.Length is < MinimumTicketBytes or > MaxTicketBytes)
            return false;
        if (BinaryPrimitives.ReadUInt32BigEndian(ticket[..4]) != Magic || ticket[4] != TicketV1)
            return false;
        int audienceLength = BinaryPrimitives.ReadUInt16BigEndian(ticket.Slice(57, 2));
        int claimsLength = BinaryPrimitives.ReadUInt16BigEndian(ticket.Slice(59, 2));
        if (audienceLength is < 1 or > MaxAudienceBytes || claimsLength > MaxClaimsBytes)
            return false;
        int unsignedLength;
        try
        {
            unsignedLength = checked(PrefixSize + audienceLength + claimsLength);
        }
        catch (OverflowException)
        {
            return false;
        }
        if (ticket.Length != unsignedLength + TagSize)
            return false;

        Span<byte> actualTag = stackalloc byte[TagSize];
        byte[] keyCopy = key.ToArray();
        try
        {
            using var hmac = new HMACSHA256(keyCopy);
            if (!hmac.TryComputeHash(ticket[..unsignedLength], actualTag, out int written) || written != TagSize)
                return false;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(keyCopy);
        }
        bool validTag = CryptographicOperations.FixedTimeEquals(actualTag, ticket[unsignedLength..]);
        CryptographicOperations.ZeroMemory(actualTag);
        if (!validTag || BinaryPrimitives.ReadUInt32BigEndian(ticket.Slice(5, 4)) != expectedKeyId)
            return false;

        ulong issuedRaw = BinaryPrimitives.ReadUInt64BigEndian(ticket.Slice(9, 8));
        ulong expiresRaw = BinaryPrimitives.ReadUInt64BigEndian(ticket.Slice(17, 8));
        if (issuedRaw > long.MaxValue || expiresRaw > long.MaxValue)
            return false;
        long issuedAt = (long)issuedRaw;
        long expiresAt = (long)expiresRaw;
        if (expiresAt < issuedAt
            || expiresAt - issuedAt > maxLifetimeSeconds
            || issuedAt > now + clockSkewSeconds
            || expiresAt < now - clockSkewSeconds)
        {
            return false;
        }
        ReadOnlySpan<byte> audience = ticket.Slice(PrefixSize, audienceLength);
        if (!audience.SequenceEqual(expectedAudience))
            return false;

        Guid subject = new(ticket.Slice(41, 16), bigEndian: true);
        if (subject == Guid.Empty)
            return false;
        parsed = new ParsedJoinTicket(
            new JoinTicketNonce(
                BinaryPrimitives.ReadUInt64BigEndian(ticket.Slice(25, 8)),
                BinaryPrimitives.ReadUInt64BigEndian(ticket.Slice(33, 8))),
            subject,
            issuedAt,
            expiresAt,
            ticket.Slice(PrefixSize + audienceLength, claimsLength).ToArray());
        return true;
    }

    public static void ValidateTicketSize(int length, string parameterName)
    {
        if (length is < MinimumTicketBytes or > MaxTicketBytes)
            throw new ArgumentException($"Join ticket must be between {MinimumTicketBytes} and {MaxTicketBytes} bytes.", parameterName);
    }

    public static byte[] EncodeAudience(string audience, string parameterName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(audience);
        string normalized = audience.Trim();
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(normalized);
        if (bytes.Length is < 1 or > MaxAudienceBytes)
        {
            CryptographicOperations.ZeroMemory(bytes);
            throw new ArgumentException($"Join-ticket audience must be at most {MaxAudienceBytes} UTF-8 bytes.", parameterName);
        }
        return bytes;
    }

    public static long ValidateLifetime(TimeSpan lifetime, string parameterName)
    {
        if (lifetime <= TimeSpan.Zero || lifetime > TimeSpan.FromSeconds(MaxLifetimeSeconds))
            throw new ArgumentOutOfRangeException(parameterName, $"Join-ticket lifetime must be positive and at most {MaxLifetimeSeconds} seconds.");
        return checked((long)Math.Ceiling(lifetime.TotalSeconds));
    }

    public static long ValidateClockSkew(TimeSpan clockSkew, string parameterName)
    {
        if (clockSkew < TimeSpan.Zero || clockSkew > TimeSpan.FromSeconds(MaxClockSkewSeconds))
            throw new ArgumentOutOfRangeException(parameterName, $"Clock skew must be between zero and {MaxClockSkewSeconds} seconds.");
        return checked((long)Math.Ceiling(clockSkew.TotalSeconds));
    }
}

internal readonly record struct JoinTicketNonce(ulong High, ulong Low);

internal sealed class JoinTicketReplayCache
{
    private readonly ReplayEntry[] _heap;
    private readonly Dictionary<JoinTicketNonce, int> _indices;
    private int _count;

    internal JoinTicketReplayCache(int capacity)
    {
        if (capacity is < 1 or > JoinTicketWire.MaxReplayCapacity)
            throw new ArgumentOutOfRangeException(nameof(capacity));
        _heap = new ReplayEntry[capacity];
        _indices = new Dictionary<JoinTicketNonce, int>(capacity);
    }

    internal int Count => _count;

    internal bool TrySpend(
        JoinTicketNonce nonce,
        long expiresAt,
        long oldestAcceptedExpiration)
    {
        if (_indices.TryGetValue(nonce, out int existingIndex))
        {
            if (_heap[existingIndex].ExpiresAt >= oldestAcceptedExpiration)
                return false;
            RemoveAt(existingIndex);
        }

        if (_count == _heap.Length)
        {
            if (_heap[0].ExpiresAt >= oldestAcceptedExpiration)
                return false;
            RemoveAt(0);
        }

        int index = _count;
        _indices.Add(nonce, index);
        _heap[index] = new ReplayEntry(nonce, expiresAt);
        _count++;
        SiftUp(index);
        return true;
    }

    internal void Clear()
    {
        _indices.Clear();
        Array.Clear(_heap, 0, _count);
        _count = 0;
    }

    private void RemoveAt(int index)
    {
        ReplayEntry removed = _heap[index];
        _indices.Remove(removed.Nonce);
        int lastIndex = --_count;
        if (index == lastIndex)
        {
            _heap[lastIndex] = default;
            return;
        }

        ReplayEntry moved = _heap[lastIndex];
        _heap[lastIndex] = default;
        _heap[index] = moved;
        _indices[moved.Nonce] = index;
        if (index > 0 && Compare(moved, _heap[(index - 1) / 2]) < 0)
            SiftUp(index);
        else
            SiftDown(index);
    }

    private void SiftUp(int index)
    {
        ReplayEntry entry = _heap[index];
        while (index > 0)
        {
            int parentIndex = (index - 1) / 2;
            ReplayEntry parent = _heap[parentIndex];
            if (Compare(entry, parent) >= 0)
                break;
            _heap[index] = parent;
            _indices[parent.Nonce] = index;
            index = parentIndex;
        }
        _heap[index] = entry;
        _indices[entry.Nonce] = index;
    }

    private void SiftDown(int index)
    {
        ReplayEntry entry = _heap[index];
        int half = _count / 2;
        while (index < half)
        {
            int childIndex = (index * 2) + 1;
            ReplayEntry child = _heap[childIndex];
            int rightIndex = childIndex + 1;
            if (rightIndex < _count && Compare(_heap[rightIndex], child) < 0)
            {
                childIndex = rightIndex;
                child = _heap[rightIndex];
            }
            if (Compare(entry, child) <= 0)
                break;
            _heap[index] = child;
            _indices[child.Nonce] = index;
            index = childIndex;
        }
        _heap[index] = entry;
        _indices[entry.Nonce] = index;
    }

    private static int Compare(ReplayEntry left, ReplayEntry right)
    {
        int expirationOrder = left.ExpiresAt.CompareTo(right.ExpiresAt);
        if (expirationOrder != 0)
            return expirationOrder;
        int highOrder = left.Nonce.High.CompareTo(right.Nonce.High);
        return highOrder != 0 ? highOrder : left.Nonce.Low.CompareTo(right.Nonce.Low);
    }

    private readonly record struct ReplayEntry(JoinTicketNonce Nonce, long ExpiresAt);
}

internal readonly record struct ParsedJoinTicket(
    JoinTicketNonce Nonce,
    Guid Subject,
    long IssuedAt,
    long ExpiresAt,
    byte[] Claims);

internal static class Base64Url
{
    public static string Encode(ReadOnlySpan<byte> bytes) =>
        Convert.ToBase64String(bytes)
            .TrimEnd('=')
            .Replace('+', '-')
            .Replace('/', '_');

    public static byte[] Decode(string text, int maxBytes)
    {
        if (text.Length == 0 || text.Length > checked(((maxBytes + 2) / 3) * 4))
            throw new FormatException("Base64url value is empty or exceeds the configured limit.");
        foreach (char value in text)
        {
            if (!(value is >= 'A' and <= 'Z'
                  || value is >= 'a' and <= 'z'
                  || value is >= '0' and <= '9'
                  || value is '-' or '_'))
            {
                throw new FormatException("Base64url value is not canonical.");
            }
        }
        int remainder = text.Length % 4;
        if (remainder == 1)
            throw new FormatException("Base64url value has an invalid length.");
        string padded = text.Replace('-', '+').Replace('_', '/');
        if (remainder != 0)
            padded = padded.PadRight(padded.Length + (4 - remainder), '=');
        byte[] decoded = Convert.FromBase64String(padded);
        if (decoded.Length > maxBytes || !string.Equals(Encode(decoded), text, StringComparison.Ordinal))
        {
            CryptographicOperations.ZeroMemory(decoded);
            throw new FormatException("Base64url value exceeds the configured limit or is not canonical.");
        }
        return decoded;
    }
}
#endif
