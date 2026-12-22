using System.Text.Json.Nodes;

namespace Acacia.Editor.Agentic;

internal sealed record AgenticDescriptor(
    string Name,
    string Description,
    string Scope,
    string Kind,
    bool Agent,
    JsonNode InputSchema,
    JsonNode OutputSchema
);
