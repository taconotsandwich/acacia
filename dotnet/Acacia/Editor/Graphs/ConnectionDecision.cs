namespace Acacia.Editor.Graphs;

public abstract record ConnectionDecision
{
    private ConnectionDecision() { }

    public sealed record Allowed : ConnectionDecision;

    public sealed record Rejected(string Code, string Message) : ConnectionDecision;
}
