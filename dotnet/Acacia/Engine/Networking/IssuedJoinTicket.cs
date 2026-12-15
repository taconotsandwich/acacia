#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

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
#endif
