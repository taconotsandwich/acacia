#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

public sealed class JoinTicketIssuer : IDisposable
{
    private readonly object _gate = new();
    private readonly TimeProvider _timeProvider;
    private readonly string _audience;
    private readonly byte[] _audienceBytes;
    private JoinTicketKeySnapshot? _key;

    private JoinTicketIssuer(
        JoinTicketKeySnapshot key,
        string audience,
        byte[] audienceBytes,
        TimeProvider timeProvider)
    {
        _key = key;
        _audience = audience;
        _audienceBytes = audienceBytes;
        _timeProvider = timeProvider;
    }

    public static JoinTicketIssuer Create(
        JoinTicketSigningKey key,
        string audience)
    {
        ArgumentNullException.ThrowIfNull(key);
        byte[] audienceBytes = JoinTicketWire.EncodeAudience(audience, nameof(audience));
        return new JoinTicketIssuer(
            key.CreateSnapshot(),
            audience.Trim(),
            audienceBytes,
            TimeProvider.System);
    }

    internal static JoinTicketIssuer Create(
        JoinTicketSigningKey key,
        string audience,
        TimeProvider timeProvider)
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(timeProvider);
        byte[] audienceBytes = JoinTicketWire.EncodeAudience(audience, nameof(audience));
        return new JoinTicketIssuer(key.CreateSnapshot(), audience.Trim(), audienceBytes, timeProvider);
    }

    public IssuedJoinTicket Issue(
        Guid subject,
        TimeSpan lifetime,
        ReadOnlySpan<byte> claims = default)
    {
        if (subject == Guid.Empty)
            throw new ArgumentException("Join-ticket subject must not be empty.", nameof(subject));
        long lifetimeSeconds = JoinTicketWire.ValidateLifetime(lifetime, nameof(lifetime));
        if (claims.Length > JoinTicketWire.MaxClaimsBytes)
            throw new ArgumentException($"Join-ticket claims exceed {JoinTicketWire.MaxClaimsBytes} bytes.", nameof(claims));

        lock (_gate)
        {
            JoinTicketKeySnapshot key = _key
                ?? throw new ObjectDisposedException(nameof(JoinTicketIssuer));
            long issuedAt = _timeProvider.GetUtcNow().ToUnixTimeSeconds();
            long expiresAt = checked(issuedAt + lifetimeSeconds);
            byte[] ticket = JoinTicketWire.Create(
                key.KeyId,
                key.Secret,
                issuedAt,
                expiresAt,
                subject,
                _audienceBytes,
                claims);
            return new IssuedJoinTicket(
                ticket,
                subject,
                _audience,
                DateTimeOffset.FromUnixTimeSeconds(expiresAt));
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~JoinTicketIssuer()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            _key?.Dispose();
            _key = null;
            CryptographicOperations.ZeroMemory(_audienceBytes);
        }
    }

    public override string ToString() => $"JoinTicketIssuer(Audience={_audience}, redacted)";
}
#endif
