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

    /// <summary>Issue tickets for <paramref name="audience"/>, signed with a copy of <paramref name="key"/>.</summary>
    public JoinTicketIssuer(JoinTicketSigningKey key, string audience)
        : this(key, audience, TimeProvider.System) { }

    internal JoinTicketIssuer(JoinTicketSigningKey key, string audience, TimeProvider timeProvider)
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(timeProvider);
        _audienceBytes = JoinTicketWire.EncodeAudience(audience, nameof(audience));
        _audience = audience.Trim();
        _key = key.CreateSnapshot();
        _timeProvider = timeProvider;
    }

    /// <summary>The audience of every ticket, without the white space around it.</summary>
    public string Audience => _audience;

    public IssuedJoinTicket Issue(Guid subject, TimeSpan lifetime, ReadOnlySpan<byte> claims = default)
    {
        if (subject == Guid.Empty)
            throw new ArgumentException("Join-ticket subject must not be empty.", nameof(subject));
        long lifetimeSeconds = JoinTicketWire.ValidateLifetime(lifetime, nameof(lifetime));
        if (claims.Length > JoinTicketWire.MaxClaimsBytes)
            throw new ArgumentException(
                $"Join-ticket claims exceed {JoinTicketWire.MaxClaimsBytes} bytes.",
                nameof(claims)
            );

        lock (_gate)
        {
            JoinTicketKeySnapshot key = _key ?? throw new ObjectDisposedException(nameof(JoinTicketIssuer));
            long issuedAt = _timeProvider.GetUtcNow().ToUnixTimeSeconds();
            long expiresAt = checked(issuedAt + lifetimeSeconds);
            byte[] ticket = JoinTicketWire.Create(
                key.KeyId,
                key.Secret,
                issuedAt,
                expiresAt,
                subject,
                _audienceBytes,
                claims
            );
            return new IssuedJoinTicket(ticket, subject, _audience, DateTimeOffset.FromUnixTimeSeconds(expiresAt));
        }
    }

    /// <summary>Erases the key. One that is never disposed is erased by its own finalizer.</summary>
    public void Dispose()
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
