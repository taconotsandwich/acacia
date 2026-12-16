using System.Text.Json;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalFixedField(
    string Name,
    string RustType,
    IReadOnlyList<string> MemberPath,
    int Size,
    int Align,
    byte TypeTag,
    bool Replicated,
    bool Predict,
    bool Interpolate,
    bool HasInitializer,
    JsonElement DefaultValue,
    CanonicalReferenceContract? ReferenceContract,
    IReadOnlyList<string> FormerNames
);
