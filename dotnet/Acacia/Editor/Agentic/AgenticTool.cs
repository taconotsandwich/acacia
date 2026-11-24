using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;

namespace Acacia.Editor.Agentic;

public enum AgenticToolKind { Mutation, Query }

[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class AgenticToolAttribute(string name) : Attribute
{
    public string Name { get; } = name;
    public string Description { get; set; } = "";
    public AgenticToolKind Kind { get; set; } = AgenticToolKind.Mutation;
}

public sealed class AgenticToolException(string code, string message) : Exception(message)
{
    public string Code { get; } = code;
}

internal sealed record AgenticDeclaration(string Name, string Description, string Kind);
internal sealed record AgenticDescriptor(string Name, string Description, string Kind, JsonNode InputSchema, JsonNode OutputSchema);

internal sealed record AgenticToolEntry(AgenticDescriptor Descriptor, Func<JsonElement, CancellationToken, ValueTask<JsonElement>> Invoke)
{
    public static AgenticToolEntry Create<TArguments, TResult>(string name, string description,
        AgenticToolKind kind, Func<TArguments, CancellationToken, ValueTask<TResult>> invoke, bool returnsVoid = false)
    {
        if (string.IsNullOrEmpty(name) || name.Length > 160 || name.Any(c => !char.IsAsciiLetterOrDigit(c) && c is not '.' and not '_' and not '-'))
            throw new ArgumentException("Invalid agentic tool name", nameof(name));
        // Each entry owns its serializer metadata so retiring the session releases plugin types.
        var options = new JsonSerializerOptions
        {
            TypeInfoResolver = new AgenticJsonResolver(),
            PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
            UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
            RespectNullableAnnotations = true,
            RespectRequiredConstructorParameters = true,
        };
        var schemaOptions = new JsonSchemaExporterOptions { TreatNullObliviousAsNonNullable = true };
        var descriptor = new AgenticDescriptor(name, description,
            kind == AgenticToolKind.Query ? "query" : "mutation",
            options.GetJsonSchemaAsNode(typeof(TArguments), schemaOptions),
            returnsVoid ? new JsonObject { ["type"] = "null" } : options.GetJsonSchemaAsNode(typeof(TResult), schemaOptions));
        return new(descriptor, async (arguments, cancellation) =>
        {
            TArguments decoded;
            try
            {
                if (arguments.ValueKind != JsonValueKind.Object)
                    throw new JsonException("Arguments must be an object");
                decoded = arguments.Deserialize<TArguments>(options)
                    ?? throw new JsonException("Arguments cannot be null");
            }
            catch (JsonException error) { throw new AgenticToolException("invalid_arguments", error.Message); }
            var result = await invoke(decoded, cancellation);
            try { return JsonSerializer.SerializeToElement(result, options); }
            catch (JsonException error) { throw new AgenticToolException("invalid_result", error.Message); }
        });
    }
}

internal sealed partial class AgenticTools
{
    private readonly Dictionary<string, AgenticToolEntry> entries;
    public AgenticTools(IEnumerable<AgenticToolEntry> entries)
    {
        this.entries = new(StringComparer.Ordinal);
        foreach (var entry in entries)
            if (!this.entries.TryAdd(entry.Descriptor.Name, entry))
                throw new InvalidOperationException($"Multiple agentic tools declare '{entry.Descriptor.Name}'");
    }

    public AgenticDescriptor[] List() => entries.Values.Select(entry => entry.Descriptor).OrderBy(entry => entry.Name, StringComparer.Ordinal).ToArray();
    public AgenticDeclaration[] Declarations => List().Select(entry => new AgenticDeclaration(entry.Name, entry.Description, entry.Kind)).ToArray();

    private async Task<object> Invoke(string operation, JsonElement arguments, CancellationToken cancellation)
    {
        try
        {
            if (!entries.TryGetValue(operation, out var entry))
                throw new AgenticToolException("missing_tool", $"No tool named '{operation}' is loaded");
            return new { value = await entry.Invoke(arguments, cancellation) };
        }
        catch (OperationCanceledException) when (cancellation.IsCancellationRequested) { return new { error = new { code = "cancelled", message = "Invocation cancelled" } }; }
        catch (AgenticToolException error) { return new { error = new { code = error.Code, message = error.Message } }; }
        catch (Exception error) { return new { error = new { code = "tool_failed", message = error.Message } }; }
    }
}
