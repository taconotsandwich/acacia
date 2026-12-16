using System.Text.Json;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalDynamicField(
    string Name,
    IReadOnlyList<string> MemberPath,
    byte Kind,
    byte ElementTag,
    byte KeyTag,
    byte ValueTag,
    bool Replicated,
    bool Predict,
    bool Interpolate,
    bool HasInitializer,
    JsonElement DefaultValue,
    CanonicalReferenceContract? ReferenceContract,
    IReadOnlyList<CanonicalAggregateLeaf> ElementLayout,
    IReadOnlyList<CanonicalAggregateLeaf> KeyLayout,
    IReadOnlyList<CanonicalAggregateLeaf> ValueLayout,
    IReadOnlyList<string> FormerNames
);
