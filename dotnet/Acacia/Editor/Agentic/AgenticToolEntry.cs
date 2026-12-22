using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;
using Acacia.Shared;

namespace Acacia.Editor.Agentic;

internal sealed record AgenticToolEntry(
    AgenticDescriptor Descriptor,
    Func<JsonElement, CancellationToken, ValueTask<JsonElement>> Invoke
)
{
    public static AgenticToolEntry Create<TArguments, TResult>(
        string name,
        string description,
        AgenticToolKind kind,
        Func<TArguments, CancellationToken, ValueTask<TResult>> invoke,
        bool returnsVoid = false
    )
    {
        if (!EditorDeclarationValidation.IsValidAgenticToolName(name))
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
        var descriptor = new AgenticDescriptor(
            name,
            description,
            "session",
            kind == AgenticToolKind.Query ? "query" : "mutation",
            true,
            options.GetJsonSchemaAsNode(typeof(TArguments), schemaOptions),
            returnsVoid
                ? new JsonObject { ["type"] = "null" }
                : options.GetJsonSchemaAsNode(typeof(TResult), schemaOptions)
        );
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
            catch (JsonException error)
            {
                throw new AgenticToolException("invalid_arguments", error.Message);
            }
            var result = await invoke(decoded, cancellation);
            try
            {
                return JsonSerializer.SerializeToElement(result, options);
            }
            catch (JsonException error)
            {
                throw new AgenticToolException("invalid_result", error.Message);
            }
        });
    }
}
