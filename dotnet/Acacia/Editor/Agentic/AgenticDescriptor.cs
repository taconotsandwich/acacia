using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using Acacia.Shared;

namespace Acacia.Editor.Agentic;

internal sealed record AgenticDescriptor(
    string Name,
    string Description,
    string Kind,
    JsonNode InputSchema,
    JsonNode OutputSchema
);
