using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalReferenceImplementer(string FullName, ulong TypeId);
