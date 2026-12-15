using System.Text.Json.Nodes;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;
using Acacia.Shared;

namespace Acacia.Editor.Agentic;

[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class AgenticToolAttribute(string name) : Attribute
{
    public string Name { get; } = name;
    public string Description { get; set; } = "";
    public AgenticToolKind Kind { get; set; } = AgenticToolKind.Mutation;
}
