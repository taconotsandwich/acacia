namespace Acacia.Editor.Agentic;

public sealed class AgenticToolException(string code, string message) : Exception(message)
{
    public string Code { get; } = code;
}
