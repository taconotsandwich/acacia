using System.Text.Json.Serialization;

namespace Acacia.Engine.Tests;

[JsonSerializable(typeof(HttpClientRequestDto))]
[JsonSerializable(typeof(HttpClientResponseDto))]
internal partial class HttpFoundationJsonContext : JsonSerializerContext;
