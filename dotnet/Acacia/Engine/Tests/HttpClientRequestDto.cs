using System.Text.Json.Serialization;

namespace Acacia.Engine.Tests;

internal sealed record HttpClientRequestDto(
    [property: JsonPropertyName("playerId")] string PlayerId);
