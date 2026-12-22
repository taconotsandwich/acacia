using System.Text.Json.Nodes;

namespace Acacia.Editor.Routes;

internal sealed record RouteDescriptor(
    string Name,
    string Description,
    string Scope,
    string Kind,
    bool Agent,
    JsonNode InputSchema,
    JsonNode OutputSchema
);
