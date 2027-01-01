namespace Acacia.Engine.Networking;

/// <summary>Why a networking call or a connection failed.</summary>
public abstract record NetError
{
    private protected NetError() { }

    /// <summary>The status the C ABI gives this error.</summary>
    internal abstract NetStatusCode Status { get; }

    /// <summary>What a person reads about the error.</summary>
    public abstract override string ToString();

    /// <summary>Reading or writing a file or a socket failed.</summary>
    public sealed record IO(string Detail) : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.IO;

        public override string ToString() => $"io error: {Detail}";
    }

    /// <summary>A message could not be written to or read from its wire form.</summary>
    public sealed record Codec(string Detail) : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.Codec;

        public override string ToString() => $"codec error: {Detail}";
    }

    /// <summary>A bounded outbound queue is full. Drop the message, or send it again later.</summary>
    public sealed record Backpressure : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.Backpressure;

        public override string ToString() => "backpressure: outbound queue full";
    }

    /// <summary>The target is not connected.</summary>
    public sealed record NotConnected : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.NotConnected;

        public override string ToString() => "not connected";
    }

    /// <summary>The message type already has another channel.</summary>
    public sealed record Conflict : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.Conflict;

        public override string ToString() => "conflict: type already registered with a different channel kind";
    }

    /// <summary>The transport or its configuration failed.</summary>
    public sealed record Transport(string Detail) : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.Transport;

        public override string ToString() => $"transport error: {Detail}";
    }

    /// <summary>The server refused the credentials.</summary>
    public sealed record AuthRejected(string Detail) : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.AuthRejected;

        public override string ToString() => $"auth rejected: {Detail}";
    }

    /// <summary>A payload of <paramref name="Size"/> bytes is over the application payload limit.</summary>
    public sealed record FrameTooLarge(int Size) : NetError
    {
        internal override NetStatusCode Status => NetStatusCode.FrameTooLarge;

        public override string ToString() =>
            $"frame too large: {Size} bytes exceeds {NetworkPayloadLimits.MaxApplicationPayloadBytes}";
    }

    /// <summary>
    /// The error a networking status names. <paramref name="detail"/> is what the native side said about it, and
    /// <paramref name="size"/> the byte count of the payload the call was given.
    /// </summary>
    internal static NetError FromStatus(uint status, string detail, int size) =>
        (NetStatusCode)status switch
        {
            NetStatusCode.IO => new IO(detail),
            NetStatusCode.Codec => new Codec(detail),
            NetStatusCode.Backpressure => new Backpressure(),
            NetStatusCode.NotConnected => new NotConnected(),
            NetStatusCode.Conflict => new Conflict(),
            NetStatusCode.AuthRejected => new AuthRejected(detail),
            NetStatusCode.FrameTooLarge => new FrameTooLarge(size),
            _ => new Transport(detail),
        };
}
