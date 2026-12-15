using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalStructLayout(
    int Size,
    int Alignment,
    IReadOnlyList<CanonicalFieldLayout> Fields);
