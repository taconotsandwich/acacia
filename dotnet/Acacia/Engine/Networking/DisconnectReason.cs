namespace Acacia.Engine.Networking;

/// <summary>Why a connection ended.</summary>
public abstract record DisconnectReason
{
    private protected DisconnectReason() { }

    /// <summary>The number that names this reason in an engine event.</summary>
    internal abstract byte Code { get; }

    /// <summary>The text that goes with <see cref="Code"/>.</summary>
    internal virtual string Text => string.Empty;

    /// <summary>This side closed the connection.</summary>
    public sealed record LocalClose : DisconnectReason
    {
        internal override byte Code => 0;
    }

    /// <summary>The other side closed the connection.</summary>
    public sealed record RemoteClose : DisconnectReason
    {
        internal override byte Code => 1;
    }

    /// <summary>The connection was lost, by a timeout or a transport error.</summary>
    public sealed record Lost(string Detail) : DisconnectReason
    {
        internal override byte Code => 2;
        internal override string Text => Detail;
    }

    /// <summary>The server refused the credentials.</summary>
    public sealed record AuthRejected(string Detail) : DisconnectReason
    {
        internal override byte Code => 3;
        internal override string Text => Detail;
    }

    /// <summary>The reason an engine event names with <paramref name="code"/> and <paramref name="text"/>.</summary>
    internal static DisconnectReason FromCode(byte code, string text) =>
        code switch
        {
            0 => new LocalClose(),
            1 => new RemoteClose(),
            3 => new AuthRejected(text),
            _ => new Lost(text),
        };
}
