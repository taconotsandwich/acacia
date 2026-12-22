using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;
using Acacia.Shared;

namespace Acacia.Editor.Routes;

internal sealed record RouteEntry(
    RouteDescriptor Descriptor,
    Func<JsonElement, CancellationToken, ValueTask<JsonElement>> Invoke
)
{
    public static RouteEntry Create<TArguments, TResult>(
        string name,
        string description,
        RouteScope scope,
        RouteKind kind,
        bool agent,
        Func<TArguments, CancellationToken, ValueTask<TResult>> invoke,
        bool returnsVoid = false
    )
    {
        if (EditorDeclarationValidation.RouteNameError(name, scope.ToString()) is { } error)
            throw new ArgumentException($"Route '{name}': {error}", nameof(name));
        // Each entry owns its serializer metadata so retiring the session releases plugin types.
        var options = new JsonSerializerOptions
        {
            TypeInfoResolver = new RouteJsonResolver(),
            PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
            UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
            RespectNullableAnnotations = true,
            RespectRequiredConstructorParameters = true,
        };
        var schemaOptions = new JsonSchemaExporterOptions { TreatNullObliviousAsNonNullable = true };
        var descriptor = new RouteDescriptor(
            name,
            description,
            Label(scope),
            Label(kind),
            agent,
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
                throw new RouteException("invalid_arguments", error.Message);
            }
            var result = await invoke(decoded, cancellation);
            try
            {
                return JsonSerializer.SerializeToElement(result, options);
            }
            catch (JsonException error)
            {
                throw new RouteException("invalid_result", error.Message);
            }
        });
    }

    private static string Label(Enum member) => JsonNamingPolicy.CamelCase.ConvertName(member.ToString());
}
