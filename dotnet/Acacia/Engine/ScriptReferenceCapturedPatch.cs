using System.Collections.Immutable;

namespace Acacia.Engine;

internal sealed class ScriptReferenceCapturedPatch
{
    internal ScriptReferenceCapturedPatch(
        uint fieldId,
        string fieldName,
        int fixedOffset,
        ImmutableArray<byte> expectedPrevious,
        ReadOnlySpan<byte> detachedReplacement
    )
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        FieldId = fieldId;
        FieldName = fieldName;
        FixedOffset = fixedOffset;
        ExpectedPrevious = expectedPrevious;
        DetachedReplacement = ImmutableArray.CreateRange(detachedReplacement.ToArray());
    }

    internal uint FieldId { get; }

    internal string FieldName { get; }

    internal int FixedOffset { get; }

    internal ImmutableArray<byte> ExpectedPrevious { get; }

    internal ImmutableArray<byte> DetachedReplacement { get; }
}
