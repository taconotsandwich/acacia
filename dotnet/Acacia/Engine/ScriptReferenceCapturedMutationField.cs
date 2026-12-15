using System.Collections.Immutable;

namespace Acacia.Engine;

internal sealed record ScriptReferenceCapturedMutationField(
    uint FieldId,
    string FieldName,
    ImmutableArray<byte> Data);
