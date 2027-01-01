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

    /// <summary>
    /// Accept the tickets signed with <paramref name="key"/> that <paramref name="options"/> allow. The key is copied.
    /// </summary>
    public JoinTicketAuthenticator(JoinTicketSigningKey key, JoinTicketValidationOptions options)
        : this(key, options, TimeProvider.System) { }

    internal JoinTicketAuthenticator(
        JoinTicketSigningKey key,
        JoinTicketValidationOptions options,
        TimeProvider timeProvider
    )
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(timeProvider);
        _audienceBytes = JoinTicketWire.EncodeAudience(options.Audience, nameof(options));
        _clockSkewSeconds = JoinTicketWire.ValidateClockSkew(options.ClockSkew, nameof(options));
        _maxLifetimeSeconds = JoinTicketWire.ValidateLifetime(options.MaxLifetime, nameof(options));
        if (options.ReplayCapacity is < 1 or > JoinTicketWire.MaxReplayCapacity)
        {
            throw new ArgumentOutOfRangeException(
                nameof(options),
                $"Replay capacity must be between 1 and {JoinTicketWire.MaxReplayCapacity}."
            );
        }
        _audience = options.Audience.Trim();
        _replayCapacity = options.ReplayCapacity;
        _replayCache = new JoinTicketReplayCache(_replayCapacity);
        _key = key.CreateSnapshot();
        _timeProvider = timeProvider;
    }

    /// <summary>The audience a ticket has to be issued for.</summary>
    public string Audience => _audience;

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

    /// <summary>Erases the key. One that is never disposed is erased by its own finalizer.</summary>
    public void Dispose()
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
