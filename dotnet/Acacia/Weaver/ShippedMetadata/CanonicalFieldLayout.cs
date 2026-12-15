using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal sealed record CanonicalFieldLayout(int Offset, CanonicalFixedField Field);
