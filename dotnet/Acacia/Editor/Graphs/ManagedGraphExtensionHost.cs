using System.Text;
using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor.Graphs;

/// <summary>
/// Dispatches graph schema, live-adapter, and node-preview calls from the native
/// editor host to the declared C# graph providers in the active startup session.
/// </summary>
internal sealed class ManagedGraphExtensionHost
{
    internal static readonly ManagedGraphExtensionHost Empty = new(
        Array.Empty<GraphSchemaEntry>(),
        Array.Empty<GraphLiveAdapterEntry>(),
        Array.Empty<GraphNodePreviewProviderEntry>()
    );

    private readonly IReadOnlyList<GraphSchemaEntry> _schemas;
    private readonly IReadOnlyList<GraphLiveAdapterEntry> _liveAdapters;
    private readonly IReadOnlyList<GraphNodePreviewProviderEntry> _previewProviders;

    internal ManagedGraphExtensionHost(
        IReadOnlyList<GraphSchemaEntry> schemas,
        IReadOnlyList<GraphLiveAdapterEntry> liveAdapters,
        IReadOnlyList<GraphNodePreviewProviderEntry> previewProviders
    )
    {
        _schemas = schemas;
        _liveAdapters = liveAdapters;
        _previewProviders = previewProviders;
    }

    internal IReadOnlyList<GraphSchemaDeclaration> SchemaDeclarations =>
        _schemas.Select(entry => new GraphSchemaDeclaration(entry.Domain)).ToArray();

    internal IReadOnlyList<GraphLiveAdapterDeclaration> LiveAdapterDeclarations =>
        _liveAdapters.Select(entry => new GraphLiveAdapterDeclaration(entry.Domain)).ToArray();

    internal IReadOnlyList<GraphNodePreviewProviderDeclaration> NodePreviewProviderDeclarations =>
        _previewProviders.Select(entry => new GraphNodePreviewProviderDeclaration(entry.Domain)).ToArray();

    internal string Call(string callJson)
    {
        try
        {
            using var doc = JsonDocument.Parse(callJson);
            var root = doc.RootElement;
            var operation =
                root.TryGetProperty("operation", out var opProp) && opProp.ValueKind == JsonValueKind.String
                    ? opProp.GetString() ?? string.Empty
                    : throw new InvalidOperationException("Graph extension call is missing 'operation'.");
            var arguments = root.TryGetProperty("arguments", out var argsProp) ? argsProp : default;

            var payloadJson = operation switch
            {
                "graphSchemas" => SchemasJson(),
                "graphConnections" => ConnectionsJson(arguments),
                "graphValidate" => ValidateJson(arguments),
                "graphPropertyChoices" => PropertyChoicesJson(arguments),
                "graphSubgraphDescriptor" => SubgraphDescriptorJson(arguments),
                "graphContextActions" => ContextActionsJson(arguments),
                "graphExecuteContextAction" => ExecuteContextActionJson(arguments),
                "graphSearchEntries" => SearchEntriesJson(arguments),
                "graphLiveAdapters" => LiveAdaptersJson(),
                "graphLiveMapSnapshot" => LiveMapSnapshotJson(arguments),
                "graphNodePreviewProviders" => NodePreviewProvidersJson(),
                "graphNodePreview" => NodePreviewJson(arguments),
                _ => throw new InvalidOperationException($"Unknown graph extension operation '{operation}'."),
            };

            return WrapOk(payloadJson);
        }
        catch (Exception error)
        {
            return WrapError(error.Message);
        }
    }

    private string SchemasJson()
    {
        var schemas = new List<JsonElement>();
        var failures = new List<string>();
        foreach (var entry in _schemas)
        {
            try
            {
                var schema = entry.Create().Schema();
                if (!string.Equals(schema.Domain, entry.Domain, StringComparison.Ordinal))
                {
                    throw new InvalidOperationException($"it describes the domain '{schema.Domain}'");
                }

                schemas.Add(GraphJson.SerializeToElement(schema));
            }
            catch (Exception error)
            {
                failures.Add($"The graph schema of '{entry.Domain}' is unavailable: {error.Message}");
            }
        }

        return SerializeEnvelopeObject(writer =>
        {
            writer.WritePropertyName("schemas");
            writer.WriteStartArray();
            foreach (var schema in schemas)
            {
                schema.WriteTo(writer);
            }

            writer.WriteEndArray();
            WriteStringArray(writer, "failures", failures);
        });
    }

    private string ConnectionsJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var graph = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("graph"));
        var proposals = arguments.GetProperty("proposals");
        var decisions = new List<ConnectionDecision>(proposals.GetArrayLength());
        foreach (var proposal in proposals.EnumerateArray())
        {
            var outputId = PortId.Parse(proposal.GetProperty("output").GetString() ?? string.Empty);
            var inputId = PortId.Parse(proposal.GetProperty("input").GetString() ?? string.Empty);
            var output = ResolveEnd(graph, outputId);
            var input = ResolveEnd(graph, inputId);
            decisions.Add(provider.ConnectionPolicy(graph, output, input));
        }

        return GraphJson.Serialize(decisions);
    }

    private string ValidateJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var graph = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("graph"));
        var diagnostics = new GraphDiagnostics();
        provider.Validate(graph, diagnostics);
        return GraphJson.Serialize(diagnostics);
    }

    private string PropertyChoicesJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var source = arguments.GetProperty("source").GetString()
            ?? throw new InvalidOperationException("Missing choice source.");
        var filter =
            arguments.TryGetProperty("filter", out var filterProp) && filterProp.ValueKind == JsonValueKind.String
                ? filterProp.GetString()
                : null;
        var files = arguments
            .GetProperty("files")
            .EnumerateArray()
            .Select(item => item.GetString() ?? string.Empty)
            .ToArray();
        var choices = provider.PropertyChoices(source, filter, files);
        return GraphJson.Serialize(choices);
    }

    private string SubgraphDescriptorJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var graph = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("graph"));
        var descriptor = provider.SubgraphDescriptor(graph);
        return descriptor is null ? "null" : GraphJson.Serialize(descriptor);
    }

    private string ContextActionsJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var graph = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("graph"));
        var target = GraphJson.Deserialize<GraphContextTarget>(arguments.GetProperty("target"));
        var actions = provider.ContextActions(graph, target);
        return GraphJson.Serialize(actions);
    }

    private string ExecuteContextActionJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var graph = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("graph"));
        var action = arguments.GetProperty("action").GetString()
            ?? throw new InvalidOperationException("Missing context action.");
        var target = GraphJson.Deserialize<GraphContextTarget>(arguments.GetProperty("target"));
        var outcome = provider.ExecuteContextAction(graph, action, target);
        return GraphJson.Serialize(outcome);
    }

    private string SearchEntriesJson(JsonElement arguments)
    {
        var provider = CreateSchemaProvider(RequireDomain(arguments));
        var graph = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("graph"));
        var query =
            arguments.TryGetProperty("query", out var queryProp) && queryProp.ValueKind == JsonValueKind.String
                ? queryProp.GetString() ?? string.Empty
                : string.Empty;
        var entries = provider.SearchEntries(graph, query);
        return GraphJson.Serialize(entries);
    }

    private string LiveAdaptersJson()
    {
        var adapters = new List<(string Domain, string InspectionDomain)>();
        var failures = new List<string>();
        foreach (var entry in _liveAdapters)
        {
            try
            {
                var adapter = entry.Create();
                if (!string.Equals(adapter.GraphDomain, entry.Domain, StringComparison.Ordinal))
                {
                    throw new InvalidOperationException($"it describes the domain '{adapter.GraphDomain}'");
                }

                var inspectionDomain = adapter.InspectionDomain.Trim();
                if (inspectionDomain.Length == 0)
                {
                    throw new InvalidOperationException("its inspection domain is empty");
                }

                adapters.Add((entry.Domain, inspectionDomain));
            }
            catch (Exception error)
            {
                failures.Add($"The graph live adapter of '{entry.Domain}' is unavailable: {error.Message}");
            }
        }

        return SerializeEnvelopeObject(writer =>
        {
            writer.WritePropertyName("adapters");
            writer.WriteStartArray();
            foreach (var (domain, inspectionDomain) in adapters)
            {
                writer.WriteStartObject();
                writer.WriteString("domain", domain);
                writer.WriteString("inspectionDomain", inspectionDomain);
                writer.WriteEndObject();
            }

            writer.WriteEndArray();
            WriteStringArray(writer, "failures", failures);
        });
    }

    private string LiveMapSnapshotJson(JsonElement arguments)
    {
        var domain = RequireDomain(arguments);
        var entry = _liveAdapters.FirstOrDefault(candidate =>
            string.Equals(candidate.Domain, domain, StringComparison.Ordinal)
        ) ?? throw new InvalidOperationException($"No graph live adapter is registered for domain '{domain}'.");
        var assetId = AssetId.Parse(arguments.GetProperty("assetId").GetString() ?? string.Empty);
        var document = GraphJson.Deserialize<GraphDocument>(arguments.GetProperty("document"));
        var snapshot = GraphJson.Deserialize<GraphLiveSnapshot>(arguments.GetProperty("snapshot"));
        var adapter = entry.Create();
        var reading = adapter.MapSnapshot(new GraphLiveContext { AssetId = assetId, Document = document }, snapshot);
        return GraphJson.Serialize(reading);
    }

    private string NodePreviewProvidersJson()
    {
        var providers = new List<string>();
        var failures = new List<string>();
        foreach (var entry in _previewProviders)
        {
            try
            {
                var provider = entry.Create();
                if (!string.Equals(provider.GraphDomain, entry.Domain, StringComparison.Ordinal))
                {
                    throw new InvalidOperationException($"it describes the domain '{provider.GraphDomain}'");
                }

                providers.Add(entry.Domain);
            }
            catch (Exception error)
            {
                failures.Add($"The graph node preview provider of '{entry.Domain}' is unavailable: {error.Message}");
            }
        }

        return SerializeEnvelopeObject(writer =>
        {
            writer.WritePropertyName("providers");
            writer.WriteStartArray();
            foreach (var domain in providers)
            {
                writer.WriteStartObject();
                writer.WriteString("domain", domain);
                writer.WriteEndObject();
            }

            writer.WriteEndArray();
            WriteStringArray(writer, "failures", failures);
        });
    }

    private string NodePreviewJson(JsonElement arguments)
    {
        var domain = RequireDomain(arguments);
        var entry = _previewProviders.FirstOrDefault(candidate =>
            string.Equals(candidate.Domain, domain, StringComparison.Ordinal)
        )
            ?? throw new InvalidOperationException(
                $"No graph node preview provider is registered for domain '{domain}'."
            );
        var request = GraphJson.Deserialize<GraphNodePreviewRequest>(arguments.GetProperty("request"));
        try
        {
            var provider = entry.Create();
            var answer = provider.Preview(request)
                ?? throw new InvalidOperationException("Graph node preview provider returned null.");
            return GraphJson.Serialize(answer);
        }
        catch (Exception error)
        {
            var message = string.IsNullOrWhiteSpace(error.Message) ? error.GetType().Name : error.Message;
            var payload = GraphJson.SerializeToElement<GraphNodePreviewPayload>(
                new GraphNodePreviewPayload.Failed(message)
            );
            return SerializeEnvelopeObject(writer =>
            {
                writer.WriteString("node", request.Node.ToString());
                writer.WritePropertyName("payload");
                payload.WriteTo(writer);
                writer.WriteString("detail", error.ToString());
            });
        }
    }

    private GraphSchemaProvider CreateSchemaProvider(string domain)
    {
        var entry = _schemas.FirstOrDefault(candidate =>
            string.Equals(candidate.Domain, domain, StringComparison.Ordinal)
        ) ?? throw new InvalidOperationException($"No graph schema provider is registered for domain '{domain}'.");
        return entry.Create();
    }

    private static string RequireDomain(JsonElement arguments)
    {
        if (
            arguments.ValueKind == JsonValueKind.Object
            && arguments.TryGetProperty("domain", out var domainProp)
            && domainProp.ValueKind == JsonValueKind.String
        )
        {
            return domainProp.GetString() ?? string.Empty;
        }

        throw new InvalidOperationException("Missing graph domain argument.");
    }

    private static ConnectionEnd ResolveEnd(GraphDocument graph, PortId portId)
    {
        var resolved = graph.Port(portId)
            ?? throw new InvalidOperationException($"Graph port '{portId}' was not found in document.");
        return new ConnectionEnd { Node = resolved.Node, Port = resolved.Port };
    }

    private static string WrapOk(string payloadJson) => "{\"ok\":" + payloadJson + "}";

    private static string WrapError(string message) =>
        SerializeEnvelopeObject(writer => writer.WriteString("error", message));

    private static string SerializeEnvelopeObject(Action<Utf8JsonWriter> writeBody)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            writeBody(writer);
            writer.WriteEndObject();
        }

        return Encoding.UTF8.GetString(stream.ToArray());
    }

    private static void WriteStringArray(Utf8JsonWriter writer, string name, IReadOnlyList<string> items)
    {
        writer.WritePropertyName(name);
        writer.WriteStartArray();
        foreach (var item in items)
        {
            writer.WriteStringValue(item);
        }

        writer.WriteEndArray();
    }
}
