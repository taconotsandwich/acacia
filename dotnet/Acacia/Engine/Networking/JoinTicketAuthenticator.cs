#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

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
        TimeProvider timeProvider
    )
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

    public static JoinTicketAuthenticator Create(JoinTicketSigningKey key, JoinTicketValidationOptions options)
    {
        return Create(key, options, TimeProvider.System);
    }

    internal static JoinTicketAuthenticator Create(
        JoinTicketSigningKey key,
        JoinTicketValidationOptions options,
        TimeProvider timeProvider
    )
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(timeProvider);
        byte[] audienceBytes = JoinTicketWire.EncodeAudience(options.Audience, nameof(options));
        long skew = JoinTicketWire.ValidateClockSkew(options.ClockSkewSeconds, nameof(options));
        long lifetime = JoinTicketWire.ValidateLifetime(options.MaxLifetimeSeconds, nameof(options));
        if (options.ReplayCapacity is < 1 or > JoinTicketWire.MaxReplayCapacity)
        {
            throw new ArgumentOutOfRangeException(
                nameof(options),
                $"Replay capacity must be between 1 and {JoinTicketWire.MaxReplayCapacity}."
            );
        }
        return new JoinTicketAuthenticator(
            key.CreateSnapshot(),
            options.Audience.Trim(),
            audienceBytes,
            skew,
            lifetime,
            options.ReplayCapacity,
            timeProvider
        );
    }

    public bool TryValidate(ReadOnlySpan<byte> ticket, out JoinTicketIdentity? identity)
    {
        identity = null;
        lock (_gate)
        {
            JoinTicketKeySnapshot key = _key ?? throw new ObjectDisposedException(nameof(JoinTicketAuthenticator));
            long now = _timeProvider.GetUtcNow().ToUnixTimeSeconds();
            if (
                !JoinTicketWire.TryVerify(
                    ticket,
                    key.KeyId,
                    key.Secret,
                    _audienceBytes,
                    now,
                    _clockSkewSeconds,
                    _maxLifetimeSeconds,
                    out ParsedJoinTicket parsed
                )
            )
            {
                return false;
            }
            if (!_replayCache.TrySpend(parsed.Nonce, parsed.ExpiresAt, now - _clockSkewSeconds))
            {
                return false;
            }
            identity = new JoinTicketIdentity(
                parsed.Subject,
                DateTimeOffset.FromUnixTimeSeconds(parsed.IssuedAt),
                DateTimeOffset.FromUnixTimeSeconds(parsed.ExpiresAt),
                parsed.Claims
            );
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
