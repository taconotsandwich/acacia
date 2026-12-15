using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal sealed record CanonicalReferenceImplementer(string FullName, ulong TypeId);
