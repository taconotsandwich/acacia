using System.Text.Json.Nodes;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;
using Acacia.Shared;

namespace Acacia.Editor.Agentic;

public sealed class AgenticToolException(string code, string message) : Exception(message)
{
    public string Code { get; } = code;
}
