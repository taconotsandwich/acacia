using System.Text;
using Acacia.Shared;

namespace Acacia.Weaver.ShippedMetadata;

internal static partial class ShippedMetadataCanonicalizer
{
    private static CanonicalAggregateLeaf[] CanonicalizeLayout(
        ManifestAggregateLeaf[]? source,
        string owner,
        string field,
        string role,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts
    )
    {
        if (source is null)
            throw new WeaverException($"dynamic field '{owner}.{field}' omits {role}Layout.");
        var paths = new HashSet<string>(StringComparer.Ordinal);
        var result = new CanonicalAggregateLeaf[source.Length];
        for (int index = 0; index < source.Length; index++)
        {
            ManifestAggregateLeaf leaf = source[index];
            string path = leaf.Path
                ?? throw new WeaverException($"dynamic field '{owner}.{field}' has a {role} leaf without a path.");
            string[] segments = path.Split('.');
            if (segments.Length == 0 || segments.Any(string.IsNullOrEmpty))
            {
                throw new WeaverException($"dynamic field '{owner}.{field}' has an invalid {role} leaf path.");
            }
            if (!paths.Add(path))
            {
                throw new WeaverException(
                    $"dynamic field '{owner}.{field}' {role} aggregate contains duplicate or "
                        + $"prefix-conflicting paths '{path}' and '{path}'."
                );
            }
            byte tag = CheckedByte(leaf.Tag, $"dynamic field '{owner}.{field}' {role} leaf '{path}' tag");
            CanonicalReferenceContract? contract = CanonicalizeContract(
                leaf.ReferenceContract,
                tag == ScriptFieldTagContract.ReferenceRid,
                $"dynamic field '{owner}.{field}' {role} leaf '{path}'",
                contracts
            );
            result[index] = new CanonicalAggregateLeaf(path, tag, contract, leaf.FormerNames ?? Array.Empty<string>());
        }
        return result;
    }

    private static void ValidateDynamicFieldRoles(
        string owner,
        string name,
        byte kind,
        byte elementTag,
        byte keyTag,
        byte valueTag,
        IReadOnlyList<CanonicalAggregateLeaf> elementLayout,
        IReadOnlyList<CanonicalAggregateLeaf> keyLayout,
        IReadOnlyList<CanonicalAggregateLeaf> valueLayout
    )
    {
        string context = $"dynamic field '{owner}.{name}'";
        switch (kind)
        {
            case 0:
                RequireUnusedDynamicRole(elementTag, elementLayout, context, "element");
                RequireUnusedDynamicRole(keyTag, keyLayout, context, "key");
                if (valueTag == ScriptFieldTagContract.Aggregate)
                {
                    throw new WeaverException(
                        $"{context} scalar kind cannot use aggregate value tag {ScriptFieldTagContract.Aggregate}."
                    );
                }
                if (valueTag == ScriptFieldTagContract.ReferenceRid)
                {
                    throw new WeaverException($"{context} scalar kind cannot use a direct reference RID scalar.");
                }
                ValidateDynamicRole(valueTag, valueLayout, context, "value");
                break;
            case 1:
            case 2:
            case 4:
                ValidateDynamicRole(elementTag, elementLayout, context, "element");
                RequireUnusedDynamicRole(keyTag, keyLayout, context, "key");
                RequireUnusedDynamicRole(valueTag, valueLayout, context, "value");
                break;
            case 3:
                RequireUnusedDynamicRole(elementTag, elementLayout, context, "element");
                if (
                    keyTag
                    is ScriptFieldTagContract.AssetRef
                        or ScriptFieldTagContract.WorldRef
                        or ScriptFieldTagContract.ReferenceRid
                )
                {
                    throw new WeaverException(
                        $"{context} cannot use direct reference dictionary key tag {keyTag} "
                            + $"(unsupported dictionary key tag {keyTag})."
                    );
                }
                if (
                    keyTag == ScriptFieldTagContract.Aggregate
                    && keyLayout.Any(leaf => leaf.Tag == ScriptFieldTagContract.ReferenceRid)
                )
                {
                    throw new WeaverException(
                        $"{context} cannot contain reference RID leaves in a dictionary key layout."
                    );
                }
                if (!IsSupportedDictionaryKeyTag(keyTag, keyLayout))
                {
                    throw new WeaverException(
                        $"{context} uses unsupported dictionary key tag {keyTag} " + $"(unsupported key tag {keyTag})."
                    );
                }
                ValidateDynamicRole(keyTag, keyLayout, context, "key");
                ValidateDynamicRole(valueTag, valueLayout, context, "value");
                break;
            default:
                throw new WeaverException($"{context} has unsupported kind {kind}.");
        }
    }

    private static void RequireUnusedDynamicRole(
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string context,
        string role
    )
    {
        if (tag != 0 || layout.Count != 0)
        {
            throw new WeaverException(
                $"{context} must use unused {role} tag 0 and an empty layout, "
                    + $"found tag {tag} with {layout.Count} leaves."
            );
        }
    }

    private static void ValidateDynamicRole(
        byte tag,
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string context,
        string role
    )
    {
        if (tag == ScriptFieldTagContract.Aggregate)
        {
            if (layout.Count == 0)
            {
                throw new WeaverException(
                    $"{context} uses invalid {role} role: aggregate tag {ScriptFieldTagContract.Aggregate} "
                        + $"requires a nonempty layout ({role}Layout is empty)."
                );
            }
            ValidateAggregateLayout(layout, context, role);
            return;
        }
        if (layout.Count != 0)
        {
            throw new WeaverException(
                $"{context} supplies non-empty {role}Layout for non-aggregate {role} tag {tag}, "
                    + "which requires an empty layout."
            );
        }
        if (!IsSupportedDynamicScalarTag(tag))
        {
            throw new WeaverException(
                $"{context} uses invalid {role} role: unsupported {role} tag {tag} " + $"(unsupported tag {tag})."
            );
        }
    }

    private static bool IsSupportedDynamicScalarTag(byte tag) =>
        tag <= ScriptFieldTagContract.WorldRef || tag == ScriptFieldTagContract.ReferenceRid;

    private static bool IsSupportedDictionaryKeyTag(byte tag, IReadOnlyList<CanonicalAggregateLeaf> layout) =>
        tag == ScriptFieldTagContract.Aggregate && layout.Count != 0
        || IsSupportedDynamicScalarTag(tag)
            && tag
                is not ScriptFieldTagContract.AssetRef
                    and not ScriptFieldTagContract.WorldRef
                    and not ScriptFieldTagContract.ReferenceRid;

    private static void ValidateAggregateLayout(
        IReadOnlyList<CanonicalAggregateLeaf> layout,
        string context,
        string role
    )
    {
        var accepted = new List<string>();
        foreach (CanonicalAggregateLeaf leaf in layout)
        {
            if (!IsSupportedDynamicScalarTag(leaf.Tag))
            {
                throw new WeaverException(
                    $"{context} {role} leaf '{leaf.Path}' uses unsupported scalar tag {leaf.Tag}."
                );
            }
            string path = leaf.Path;
            if (!IsValidDottedPath(path))
            {
                throw new WeaverException($"{context} has invalid {role} aggregate path '{path}'.");
            }
            foreach (string existing in accepted)
            {
                if (
                    string.Equals(existing, path, StringComparison.Ordinal)
                    || IsDottedPathPrefix(existing, path)
                    || IsDottedPathPrefix(path, existing)
                )
                {
                    throw new WeaverException(
                        $"{context} {role} aggregate contains duplicate or prefix-conflicting "
                            + $"paths '{existing}' and '{path}'."
                    );
                }
            }
            accepted.Add(path);
        }
    }

    private static bool IsValidDottedPath(string path) =>
        path.Length != 0 && path.Split('.').All(segment => segment.Length != 0);

    private static bool IsDottedPathPrefix(string prefix, string path) =>
        path.Length > prefix.Length && path.StartsWith(prefix, StringComparison.Ordinal) && path[prefix.Length] == '.';

    private static CanonicalReferenceContract? CanonicalizeContract(
        ManifestReferenceContract? source,
        bool required,
        string context,
        Dictionary<string, Dictionary<string, CanonicalReferenceImplementer>> contracts
    )
    {
        if (!required)
        {
            if (source is not null)
                throw new WeaverException($"{context} non-RID role requires a null referenceContract.");
            return null;
        }
        if (source is null)
            throw new WeaverException($"{context} RID role requires a referenceContract object.");
        string declaredType = source.DeclaredType
            ?? throw new WeaverException($"{context} reference contract omits declaredType.");
        if (declaredType.Length == 0)
            throw new WeaverException($"{context} reference contract has an empty declaredType.");
        ManifestReferenceImplementer[] sourceImplementers = source.Implementers
            ?? throw new WeaverException($"{context} reference contract omits implementers.");
        if (!contracts.TryGetValue(declaredType, out var merged))
        {
            merged = new Dictionary<string, CanonicalReferenceImplementer>(StringComparer.Ordinal);
            contracts.Add(declaredType, merged);
        }
        var local = new Dictionary<string, CanonicalReferenceImplementer>(StringComparer.Ordinal);
        foreach (ManifestReferenceImplementer sourceImplementer in sourceImplementers)
        {
            string fullName = sourceImplementer.FullName
                ?? throw new WeaverException($"{context} reference implementer omits fullName.");
            ulong expectedTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
            if (sourceImplementer.TypeId != expectedTypeId)
            {
                throw new WeaverException(
                    $"{context} reference implementer '{fullName}' has type ID "
                        + $"0x{sourceImplementer.TypeId:X16}, expected 0x{expectedTypeId:X16}."
                );
            }
            var canonical = new CanonicalReferenceImplementer(fullName, sourceImplementer.TypeId);
            if (!local.TryAdd(fullName, canonical))
                throw new WeaverException($"{context} repeats reference implementer '{fullName}'.");
            if (
                merged.TryGetValue(fullName, out CanonicalReferenceImplementer? existing)
                && existing.TypeId != canonical.TypeId
            )
            {
                throw new WeaverException(
                    $"reference contract '{declaredType}' disagrees on implementer '{fullName}'."
                );
            }
            merged[fullName] = canonical;
        }
        return new CanonicalReferenceContract(
            declaredType,
            local.Values.OrderBy(value => value.FullName, StringComparer.Ordinal).ToArray()
        );
    }

    private static CanonicalStructLayout ComputeLayout(IReadOnlyList<CanonicalFixedField> fields)
    {
        int offset = 0;
        int alignment = 1;
        var layouts = new List<CanonicalFieldLayout>(fields.Count);
        foreach (CanonicalFixedField field in fields)
        {
            alignment = Math.Max(alignment, field.Align);
            int padding = (field.Align - offset % field.Align) % field.Align;
            offset = checked(offset + padding);
            layouts.Add(new CanonicalFieldLayout(offset, field));
            offset = checked(offset + field.Size);
        }
        int tailPadding = (alignment - offset % alignment) % alignment;
        return new CanonicalStructLayout(checked(offset + tailPadding), alignment, layouts);
    }

    private static (ulong Id, byte[] Signature) ComputeScriptFingerprint(
        string fullName,
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout
    )
    {
        var bytes = new List<byte>();
        PushString(bytes, "acacia-script-packet-layout");
        bytes.Add(0);
        PushUInt32(bytes, checked((uint)layout.Size));
        PushUInt32(bytes, checked((uint)layout.Alignment));
        CanonicalFieldLayout[] orderedFixed = layout
            .Fields.OrderBy(field => field.Offset)
            .ThenBy(field => field.Field.Name, StringComparer.Ordinal)
            .ThenBy(field => field.Field.TypeTag)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedFixed.Length));
        foreach (CanonicalFieldLayout field in orderedFixed)
        {
            PushString(bytes, field.Field.Name);
            bytes.Add(field.Field.TypeTag);
            PushUInt16(bytes, checked((ushort)field.Offset));
            PushUInt32(bytes, checked((uint)field.Field.Size));
            if (field.Field.TypeTag == ScriptFieldTagContract.ReferenceRid)
                PushPacketRole(bytes, 0, string.Empty);
        }
        CanonicalDynamicField[] orderedDynamic = dynamicFields
            .OrderBy(field => field.Name, StringComparer.Ordinal)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedDynamic.Length));
        foreach (CanonicalDynamicField field in orderedDynamic)
            PushPacketDynamicLayout(bytes, field);
        return FinishFingerprint(bytes, fullName, "script");
    }

    private static (ulong Id, byte[] Signature) ComputeReferenceFingerprint(
        string fullName,
        IReadOnlyList<CanonicalFixedField> fixedFields,
        IReadOnlyList<CanonicalDynamicField> dynamicFields,
        CanonicalStructLayout layout
    )
    {
        var bytes = new List<byte>();
        PushString(bytes, "acacia-reference-layout");
        PushUInt32(bytes, checked((uint)layout.Size));
        PushUInt32(bytes, checked((uint)layout.Alignment));
        CanonicalFieldLayout[] orderedFixed = layout
            .Fields.OrderBy(field => field.Offset)
            .ThenBy(field => field.Field.Name, Utf8OrdinalComparer.Instance)
            .ThenBy(field => field.Field.TypeTag)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedFixed.Length));
        foreach (CanonicalFieldLayout field in orderedFixed)
        {
            PushString(bytes, field.Field.Name);
            bytes.Add(field.Field.TypeTag);
            PushUInt16(bytes, checked((ushort)field.Offset));
            if (field.Field.TypeTag == ScriptFieldTagContract.ReferenceRid)
                PushString(bytes, RequireContract(field.Field.ReferenceContract, field.Field.Name));
        }
        CanonicalDynamicField[] orderedDynamic = dynamicFields
            .OrderBy(field => field.Name, Utf8OrdinalComparer.Instance)
            .ToArray();
        PushUInt32(bytes, checked((uint)orderedDynamic.Length));
        foreach (CanonicalDynamicField field in orderedDynamic)
            PushReferenceDynamicLayout(bytes, field);
        return FinishFingerprint(bytes, fullName, "reference");
    }
}
