using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal sealed record CanonicalStructLayout(
    int Size,
    int Alignment,
    IReadOnlyList<CanonicalFieldLayout> Fields);
