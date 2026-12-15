using System.Text.Json.Nodes;

namespace Acacia.Editor.Agentic;

internal sealed record AgenticDescriptor(
    string Name,
    string Description,
    string Kind,
    JsonNode InputSchema,
    JsonNode OutputSchema
);
