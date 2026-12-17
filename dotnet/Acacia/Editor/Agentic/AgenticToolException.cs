namespace Acacia.Editor.Agentic;

internal sealed class AgenticToolException(string code, string message) : Exception(message)
{
    public string Code { get; } = code;
}
