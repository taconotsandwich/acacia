using System.Text.Json.Serialization;

namespace Acacia.Engine.Tests;

internal sealed record HttpClientResponseDto(
    [property: JsonPropertyName("message")] string Message);
