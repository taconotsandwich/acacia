using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalFieldLayout(int Offset, CanonicalFixedField Field);
