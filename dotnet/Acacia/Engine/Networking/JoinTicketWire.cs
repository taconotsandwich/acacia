#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Buffers.Binary;
using System.Security.Cryptography;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Networking;

internal static class JoinTicketWire
{
    private const uint Magic = 0x41434A54;
    private const byte TicketVersion = 0;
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
        ReadOnlySpan<byte> claims
    )
    {
        Span<byte> nonce = stackalloc byte[16];
        RandomNumberGenerator.Fill(nonce);
        return Create(keyId, key, issuedAt, expiresAt, nonce, subject, audience, claims);
    }

    internal static byte[] Create(
        uint keyId,
        ReadOnlySpan<byte> key,
        long issuedAt,
        long expiresAt,
        ReadOnlySpan<byte> nonce,
        Guid subject,
        ReadOnlySpan<byte> audience,
        ReadOnlySpan<byte> claims
    )
    {
        if (nonce.Length != 16)
            throw new ArgumentException("Join-ticket nonce must be exactly 16 bytes.", nameof(nonce));
        int unsignedLength = checked(PrefixSize + audience.Length + claims.Length);
        byte[] ticket = new byte[checked(unsignedLength + TagSize)];
        Span<byte> destination = ticket;
        BinaryPrimitives.WriteUInt32BigEndian(destination[..4], Magic);
        destination[4] = TicketVersion;
        BinaryPrimitives.WriteUInt32BigEndian(destination.Slice(5, 4), keyId);
        BinaryPrimitives.WriteUInt64BigEndian(destination.Slice(9, 8), checked((ulong)issuedAt));
        BinaryPrimitives.WriteUInt64BigEndian(destination.Slice(17, 8), checked((ulong)expiresAt));
        nonce.CopyTo(destination.Slice(25, 16));
        UuidConvert.ToBigEndian(subject, destination.Slice(41, 16));
        BinaryPrimitives.WriteUInt16BigEndian(destination.Slice(57, 2), checked((ushort)audience.Length));
        BinaryPrimitives.WriteUInt16BigEndian(destination.Slice(59, 2), checked((ushort)claims.Length));
        audience.CopyTo(destination.Slice(PrefixSize, audience.Length));
        claims.CopyTo(destination.Slice(PrefixSize + audience.Length, claims.Length));
        byte[] keyCopy = key.ToArray();
        try
        {
            using var hmac = new HMACSHA256(keyCopy);
            if (
                !hmac.TryComputeHash(
                    destination[..unsignedLength],
                    destination.Slice(unsignedLength, TagSize),
                    out int written
                )
                || written != TagSize
            )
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
        out ParsedJoinTicket parsed
    )
    {
        parsed = default;
        if (ticket.Length is < MinimumTicketBytes or > MaxTicketBytes)
            return false;
        if (BinaryPrimitives.ReadUInt32BigEndian(ticket[..4]) != Magic || ticket[4] != TicketVersion)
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
        if (
            expiresAt < issuedAt
            || expiresAt - issuedAt > maxLifetimeSeconds
            || issuedAt > now + clockSkewSeconds
            || expiresAt < now - clockSkewSeconds
        )
        {
            return false;
        }
        ReadOnlySpan<byte> audience = ticket.Slice(PrefixSize, audienceLength);
        if (!audience.SequenceEqual(expectedAudience))
            return false;

        Guid subject = UuidConvert.FromBigEndian(ticket.Slice(41, 16));
        if (subject == Guid.Empty)
            return false;
        parsed = new ParsedJoinTicket(
            new JoinTicketNonce(
                BinaryPrimitives.ReadUInt64BigEndian(ticket.Slice(25, 8)),
                BinaryPrimitives.ReadUInt64BigEndian(ticket.Slice(33, 8))
            ),
            subject,
            issuedAt,
            expiresAt,
            ticket.Slice(PrefixSize + audienceLength, claimsLength).ToArray()
        );
        return true;
    }

    public static void ValidateTicketSize(int length, string parameterName)
    {
        if (length is < MinimumTicketBytes or > MaxTicketBytes)
            throw new ArgumentException(
                $"Join ticket must be between {MinimumTicketBytes} and {MaxTicketBytes} bytes.",
                parameterName
            );
    }

    public static byte[] EncodeAudience(string audience, string parameterName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(audience);
        string normalized = audience.Trim();
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(normalized);
        if (bytes.Length is < 1 or > MaxAudienceBytes)
        {
            CryptographicOperations.ZeroMemory(bytes);
            throw new ArgumentException(
                $"Join-ticket audience must be at most {MaxAudienceBytes} UTF-8 bytes.",
                parameterName
            );
        }
        return bytes;
    }

    public static long ValidateLifetime(TimeSpan lifetime, string parameterName)
    {
        if (lifetime <= TimeSpan.Zero || lifetime > TimeSpan.FromSeconds(MaxLifetimeSeconds))
            throw new ArgumentOutOfRangeException(
                parameterName,
                $"Join-ticket lifetime must be positive and at most {MaxLifetimeSeconds} seconds."
            );
        return checked((long)Math.Ceiling(lifetime.TotalSeconds));
    }

    public static long ValidateClockSkew(TimeSpan clockSkew, string parameterName)
    {
        if (clockSkew < TimeSpan.Zero || clockSkew > TimeSpan.FromSeconds(MaxClockSkewSeconds))
            throw new ArgumentOutOfRangeException(
                parameterName,
                $"Clock skew must be between zero and {MaxClockSkewSeconds} seconds."
            );
        return checked((long)Math.Ceiling(clockSkew.TotalSeconds));
    }
}
#endif
