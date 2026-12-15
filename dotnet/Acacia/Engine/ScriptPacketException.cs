namespace Acacia.Engine;

internal sealed class ScriptPacketException : InvalidOperationException
{
    internal ScriptPacketException(ScriptPacketStatus status, bool fatal, string message)
        : base(message)
    {
        Status = status;
        Fatal = fatal;
    }

    internal ScriptPacketStatus Status { get; }

    internal bool Fatal { get; }
}
