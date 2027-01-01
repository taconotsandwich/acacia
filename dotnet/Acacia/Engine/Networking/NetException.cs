namespace Acacia.Engine.Networking;

/// <summary>A networking call failed. <see cref="Error"/> says why.</summary>
public sealed class NetException : InvalidOperationException
{
    internal NetException(string message, NetError error, Exception? innerException = null)
        : base(message, innerException) => Error = error;

    /// <summary>Why the call failed.</summary>
    public NetError Error { get; }

    /// <summary>A transport or configuration failure that <paramref name="message"/> describes.</summary>
    internal static NetException Transport(string message) => new(message, new NetError.Transport(message));

    /// <summary>A payload of <paramref name="size"/> bytes that <paramref name="subject"/> cannot carry.</summary>
    internal static NetException FrameTooLarge(string subject, int size) =>
        new($"{subject} exceeds the application payload limit.", new NetError.FrameTooLarge(size));
}
