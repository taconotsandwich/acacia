#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Buffers.Binary;
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

public enum NetworkCredentialTransportPolicy : byte
{
    RequireEncryption = 0,
    AllowUnencryptedLocalDevelopment = 1,
}

public sealed class NetworkCredentials : IDisposable
{
    private readonly object _gate = new();
    private byte[]? _ticket;

    private NetworkCredentials(byte[] ticket)
    {
        _ticket = ticket;
    }

    public static NetworkCredentials JoinTicket(ReadOnlySpan<byte> ticket)
    {
        JoinTicketWire.ValidateTicketSize(ticket.Length, nameof(ticket));
        return new NetworkCredentials(ticket.ToArray());
    }

    public static NetworkCredentials JoinTicket(string base64UrlTicket)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(base64UrlTicket);
        byte[] ticket = Base64Url.Decode(base64UrlTicket, JoinTicketWire.MaxTicketBytes);
        try
        {
            JoinTicketWire.ValidateTicketSize(ticket.Length, nameof(base64UrlTicket));
            return new NetworkCredentials(ticket);
        }
        catch
        {
            CryptographicOperations.ZeroMemory(ticket);
            throw;
        }
    }

    internal byte[] CreateSnapshot()
    {
        lock (_gate)
        {
            byte[] ticket = _ticket
                ?? throw new ObjectDisposedException(nameof(NetworkCredentials));
            return ticket.ToArray();
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~NetworkCredentials()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            if (_ticket is null)
                return;
            CryptographicOperations.ZeroMemory(_ticket);
            _ticket = null;
        }
    }

    public override string ToString() => "NetworkCredentials(JoinTicket, redacted)";
}

public sealed class JoinTicketSigningKey : IDisposable
{
    public const int SecretSize = 32;

    private readonly object _gate = new();
    private byte[]? _secret;

    private JoinTicketSigningKey(uint keyId, byte[] secret)
    {
        KeyId = keyId;
        _secret = secret;
    }

    public uint KeyId { get; }

    public static JoinTicketSigningKey FromBytes(uint keyId, ReadOnlySpan<byte> secret)
    {
        if (secret.Length != SecretSize)
            throw new ArgumentException($"Join-ticket signing keys must be exactly {SecretSize} bytes.", nameof(secret));
        return new JoinTicketSigningKey(keyId, secret.ToArray());
    }

    internal JoinTicketKeySnapshot CreateSnapshot()
    {
        lock (_gate)
        {
            byte[] secret = _secret
                ?? throw new ObjectDisposedException(nameof(JoinTicketSigningKey));
            return new JoinTicketKeySnapshot(KeyId, secret.ToArray());
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~JoinTicketSigningKey()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            if (_secret is null)
                return;
            CryptographicOperations.ZeroMemory(_secret);
            _secret = null;
        }
    }

    public override string ToString() => $"JoinTicketSigningKey(KeyId={KeyId}, redacted)";
}

public sealed class JoinTicketValidationOptions
{
    public required string Audience { get; init; }
    public TimeSpan ClockSkew { get; init; } = TimeSpan.FromSeconds(5);
    public TimeSpan MaxLifetime { get; init; } = TimeSpan.FromMinutes(5);
    public int ReplayCapacity { get; init; } = 4096;
}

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

public sealed class IssuedJoinTicket : IDisposable
{
    private readonly object _gate = new();
    private byte[]? _ticket;

    internal IssuedJoinTicket(
        byte[] ticket,
        Guid subject,
        string audience,
        DateTimeOffset expiresAt)
    {
        _ticket = ticket;
        Subject = subject;
        Audience = audience;
        ExpiresAt = expiresAt;
    }

    public Guid Subject { get; }
    public string Audience { get; }
    public DateTimeOffset ExpiresAt { get; }

    public NetworkCredentials CreateCredentials()
    {
        lock (_gate)
        {
            byte[] ticket = _ticket
                ?? throw new ObjectDisposedException(nameof(IssuedJoinTicket));
            return NetworkCredentials.JoinTicket(ticket);
        }
    }

    public string ExportBase64Url()
    {
        lock (_gate)
        {
            byte[] ticket = _ticket
                ?? throw new ObjectDisposedException(nameof(IssuedJoinTicket));
            return Base64Url.Encode(ticket);
        }
    }

    internal byte[] CreateSnapshot()
    {
        lock (_gate)
        {
            byte[] ticket = _ticket
                ?? throw new ObjectDisposedException(nameof(IssuedJoinTicket));
            return ticket.ToArray();
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~IssuedJoinTicket()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            if (_ticket is null)
                return;
            CryptographicOperations.ZeroMemory(_ticket);
            _ticket = null;
        }
    }

    public override string ToString() =>
        $"IssuedJoinTicket(Subject={Subject}, Audience={Audience}, ExpiresAt={ExpiresAt:O}, redacted)";
}

public sealed record JoinTicketIdentity(
    Guid Subject,
    DateTimeOffset IssuedAt,
    DateTimeOffset ExpiresAt,
    ReadOnlyMemory<byte> Claims);

public sealed class JoinTicketAuthenticator : IDisposable
{
    private readonly object _gate = new();
    private readonly TimeProvider _timeProvider;
    private readonly string _audience;
    private readonly byte[] _audienceBytes;
    private readonly long _clockSkewSeconds;
    private readonly long _maxLifetimeSeconds;
    private readonly int _replayCapacity;
    private readonly JoinTicketReplayCache _replayCache;
    private JoinTicketKeySnapshot? _key;

    private JoinTicketAuthenticator(
        JoinTicketKeySnapshot key,
        string audience,
        byte[] audienceBytes,
        long clockSkewSeconds,
        long maxLifetimeSeconds,
        int replayCapacity,
        TimeProvider timeProvider)
    {
        _key = key;
        _audience = audience;
        _audienceBytes = audienceBytes;
        _clockSkewSeconds = clockSkewSeconds;
        _maxLifetimeSeconds = maxLifetimeSeconds;
        _replayCapacity = replayCapacity;
        _replayCache = new JoinTicketReplayCache(replayCapacity);
        _timeProvider = timeProvider;
    }

    public string Audience => _audience;

    public static JoinTicketAuthenticator Create(
        JoinTicketSigningKey key,
        JoinTicketValidationOptions options)
    {
        return Create(key, options, TimeProvider.System);
    }

    internal static JoinTicketAuthenticator Create(
        JoinTicketSigningKey key,
        JoinTicketValidationOptions options,
        TimeProvider timeProvider)
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(timeProvider);
        byte[] audienceBytes = JoinTicketWire.EncodeAudience(options.Audience, nameof(options));
        long skew = JoinTicketWire.ValidateClockSkew(options.ClockSkew, nameof(options));
        long lifetime = JoinTicketWire.ValidateLifetime(options.MaxLifetime, nameof(options));
        if (options.ReplayCapacity is < 1 or > JoinTicketWire.MaxReplayCapacity)
        {
            throw new ArgumentOutOfRangeException(
                nameof(options),
                $"Replay capacity must be between 1 and {JoinTicketWire.MaxReplayCapacity}.");
        }
        return new JoinTicketAuthenticator(
            key.CreateSnapshot(),
            options.Audience.Trim(),
            audienceBytes,
            skew,
            lifetime,
            options.ReplayCapacity,
            timeProvider);
    }

    public bool TryValidate(ReadOnlySpan<byte> ticket, out JoinTicketIdentity? identity)
    {
        identity = null;
        lock (_gate)
        {
            JoinTicketKeySnapshot key = _key
                ?? throw new ObjectDisposedException(nameof(JoinTicketAuthenticator));
            long now = _timeProvider.GetUtcNow().ToUnixTimeSeconds();
            if (!JoinTicketWire.TryVerify(
                    ticket,
                    key.KeyId,
                    key.Secret,
                    _audienceBytes,
                    now,
                    _clockSkewSeconds,
                    _maxLifetimeSeconds,
                    out ParsedJoinTicket parsed))
            {
                return false;
            }
            if (!_replayCache.TrySpend(
                    parsed.Nonce,
                    parsed.ExpiresAt,
                    now - _clockSkewSeconds))
            {
                return false;
            }
            identity = new JoinTicketIdentity(
                parsed.Subject,
                DateTimeOffset.FromUnixTimeSeconds(parsed.IssuedAt),
                DateTimeOffset.FromUnixTimeSeconds(parsed.ExpiresAt),
                parsed.Claims);
            return true;
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~JoinTicketAuthenticator()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            _key?.Dispose();
            _key = null;
            _replayCache.Clear();
            CryptographicOperations.ZeroMemory(_audienceBytes);
        }
    }

    public override string ToString() =>
        $"JoinTicketAuthenticator(Audience={_audience}, ReplayCapacity={_replayCapacity}, redacted)";
}
#endif
