using System.Text.Json.Serialization;

namespace Acacia.Editor;

/// <summary>Wire-encoded UI event drained on the host thread and forwarded to a managed editor surface.</summary>
internal sealed record WireUIEvent(
    [property: JsonPropertyName("frame")] ulong Frame,
    [property: JsonPropertyName("sequence")] ulong Sequence,
    [property: JsonPropertyName("wire")] byte[] Wire
);
