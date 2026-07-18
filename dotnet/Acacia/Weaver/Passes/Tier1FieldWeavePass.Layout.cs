using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static bool UsesReservedScriptMetadataPath(string path)
        => string.Equals(path, ReservedScriptMetadataPath, StringComparison.Ordinal) ||
           path.StartsWith(ReservedScriptMetadataPath + ".", StringComparison.Ordinal);

    private static void ValidateAggregatePaths(
        string fullName,
        IReadOnlyList<ManifestAggregateField> aggregateFields)
    {
        ValidateAcceptedPaths(
            aggregateFields.Select(field => (Path: field.Name, Owner: field.Name)),
            $"ECS aggregate fields in {fullName}",
            rejectPrefixes: false);
    }

    private static void ValidateAcceptedPaths(
        IEnumerable<(string Path, string Owner)> candidates,
        string site,
        bool rejectPrefixes)
    {
        (string Path, string Owner)[] paths = candidates
            .OrderBy(candidate => candidate.Path, StringComparer.Ordinal)
            .ThenBy(candidate => candidate.Owner, StringComparer.Ordinal)
            .ToArray();
        for (int leftIndex = 0; leftIndex < paths.Length; leftIndex++)
        {
            for (int rightIndex = leftIndex + 1; rightIndex < paths.Length; rightIndex++)
            {
                bool equal = string.Equals(
                    paths[leftIndex].Path,
                    paths[rightIndex].Path,
                    StringComparison.Ordinal);
                bool prefix = rejectPrefixes &&
                    (paths[leftIndex].Path.StartsWith(
                         paths[rightIndex].Path + ".",
                         StringComparison.Ordinal) ||
                     paths[rightIndex].Path.StartsWith(
                         paths[leftIndex].Path + ".",
                         StringComparison.Ordinal));
                if (equal || prefix)
                {
                    throw new WeaverException(
                        $"{site} contains duplicate or prefix-conflicting paths " +
                        $"'{paths[leftIndex].Path}' ({paths[leftIndex].Owner}) and " +
                        $"'{paths[rightIndex].Path}' ({paths[rightIndex].Owner}).");
                }
            }
        }
    }

    private static void ValidateTypeIds(IReadOnlyList<ManifestType> types)
    {
        var owners = new Dictionary<ulong, string>();
        foreach (ManifestType type in types.OrderBy(type => type.FullName, StringComparer.Ordinal))
        {
            Add(type.TypeId, type.FullName);
        }

        void Add(ulong typeId, string owner)
        {
            if (owners.TryGetValue(typeId, out string? previous))
            {
                throw new WeaverException(
                    $"ECS manifest type ID 0x{typeId:X16} is claimed by both {previous} and {owner}.");
            }
            owners.Add(typeId, owner);
        }
    }

    private static void ValidateDynamicLayoutShape(
        string fullName, ManifestDynamicField field)
    {
        bool invalidShape = field.Kind switch
        {
            DynamicScalarKind => field.ElementLayout.Count != 0 ||
                                 field.KeyLayout.Count != 0 || field.ValueLayout.Count != 0,
            DynamicArrayKind or DynamicListKind or DynamicSetKind =>
                field.KeyLayout.Count != 0 || field.ValueLayout.Count != 0,
            DynamicDictionaryKind => field.ElementLayout.Count != 0,
            _ => true,
        };
        if (invalidShape)
        {
            throw new WeaverException(
                $"ECS dynamic field '{fullName}.{field.Name}' has aggregate layout metadata in a role " +
                $"that is invalid for dynamic kind {field.Kind}.");
        }

        string site = $"ECS dynamic field '{fullName}.{field.Name}'";
        switch (field.Kind)
        {
            case DynamicScalarKind:
                ValidateUnusedAggregateRole(
                    site, "element", field.ElementTag, field.ElementLayout);
                ValidateUnusedAggregateRole(site, "key", field.KeyTag, field.KeyLayout);
                if (field.ValueTag == AggregateCollectionTypeTag)
                {
                    throw new WeaverException(
                        $"{site} scalar kind cannot use aggregate value tag " +
                        $"{AggregateCollectionTypeTag}.");
                }
                if (field.ValueTag == SerializedReferenceRidTypeTag)
                {
                    throw new WeaverException(
                        $"{site} scalar kind cannot use reference RID value tag " +
                        $"{SerializedReferenceRidTypeTag}; direct [Reference] fields are fixed RID slots.");
                }
                ValidateAggregateRoleLayoutTag(site, "value", field.ValueTag, field.ValueLayout);
                break;

            case DynamicArrayKind:
            case DynamicListKind:
            case DynamicSetKind:
                ValidateAggregateRoleLayoutTag(
                    site, "element", field.ElementTag, field.ElementLayout);
                ValidateUnusedAggregateRole(site, "key", field.KeyTag, field.KeyLayout);
                ValidateUnusedAggregateRole(site, "value", field.ValueTag, field.ValueLayout);
                break;

            case DynamicDictionaryKind:
                ValidateUnusedAggregateRole(
                    site, "element", field.ElementTag, field.ElementLayout);
                if (field.KeyTag is AssetRefTypeTag or WorldRefTypeTag or SerializedReferenceRidTypeTag)
                {
                    throw new WeaverException(
                        $"{site} cannot use direct reference dictionary key tag {field.KeyTag}.");
                }
                if (field.KeyLayout.Any(leaf => leaf.Tag == SerializedReferenceRidTypeTag))
                {
                    throw new WeaverException(
                        $"{site} cannot contain reference RID leaves in a dictionary key layout.");
                }
                ValidateAggregateRoleLayoutTag(site, "key", field.KeyTag, field.KeyLayout);
                ValidateAggregateRoleLayoutTag(site, "value", field.ValueTag, field.ValueLayout);
                break;

            default:
                throw new WeaverException(
                    $"{site} carries unsupported dynamic kind {field.Kind}; expected 0 through 4.");
        }
    }

    private static void ValidateAggregateRoleLayoutTag(
        string site,
        string role,
        byte tag,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag > SerializedReferenceRidTypeTag)
        {
            throw new WeaverException($"{site} uses unsupported {role} tag {tag}.");
        }
        if (tag == AggregateCollectionTypeTag && layout.Count == 0)
        {
            throw new WeaverException(
                $"{site} marks its {role} as aggregate tag {AggregateCollectionTypeTag}, but " +
                $"{role}Layout is empty.");
        }
        if (tag != AggregateCollectionTypeTag && layout.Count != 0)
        {
            throw new WeaverException(
                $"{site} supplies non-empty {role}Layout for non-aggregate {role} tag {tag}.");
        }
    }

    private static void ValidateUnusedAggregateRole(
        string site,
        string role,
        byte tag,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag != 0 || layout.Count != 0)
        {
            throw new WeaverException(
                $"{site} unused {role} role must use tag 0 and an empty layout.");
        }
    }

    /// <summary>
    /// Reproduces the shipped metadata compiler's repr(C) layout over the manifest's fixed
    /// fields, byte-for-byte, so the woven offsets equal the authoritative ones.
    /// Returns the byte offset of each fixed field, parallel to
    /// <paramref name="fields"/>.
    /// </summary>
    private static int[] ComputeLayout(IReadOnlyList<ManifestField> fields)
    {
        var offsets = new int[fields.Count];
        int offset = 0;
        for (int i = 0; i < fields.Count; i++)
        {
            int align = fields[i].Align;
            int padding = (align - (offset % align)) % align;
            offset += padding;
            offsets[i] = offset;
            offset += fields[i].Size;
        }

        return offsets;
    }

    private static Dictionary<string, uint> ComputeCanonicalFieldIds(ManifestType type)
    {
        int[] offsets = ComputeLayout(type.FixedFields);
        var fixedFields = type.FixedFields
            .Select((field, index) => (Field: field, Offset: offsets[index]))
            .OrderBy(item => item.Offset)
            .ThenBy(item => item.Field.Name, System.StringComparer.Ordinal)
            .ThenBy(item => item.Field.Tag)
            .ToArray();
        var dynamicFields = type.DynamicFields
            .OrderBy(field => field.Name, System.StringComparer.Ordinal)
            .ToArray();
        int total = checked(fixedFields.Length + dynamicFields.Length);
        if (total == 0)
            return new Dictionary<string, uint>(System.StringComparer.Ordinal);
        var result = new Dictionary<string, uint>(total, System.StringComparer.Ordinal);
        uint fieldId = 1;
        foreach ((ManifestField field, _) in fixedFields)
        {
            if (!result.TryAdd(field.Name, fieldId++))
                throw new WeaverException($"layout '{type.FullName}' repeats canonical field '{field.Name}'.");
        }
        foreach (ManifestDynamicField field in dynamicFields)
        {
            if (!result.TryAdd(field.Name, fieldId++))
                throw new WeaverException($"layout '{type.FullName}' repeats canonical field '{field.Name}'.");
        }
        return result;
    }

    private static uint CanonicalFieldId(ManifestType type, string storageName)
    {
        Dictionary<string, uint> fieldIds = ComputeCanonicalFieldIds(type);
        return fieldIds.TryGetValue(storageName, out uint fieldId)
            ? fieldId
            : throw new WeaverException(
                $"layout '{type.FullName}' has no deterministic field ID for '{storageName}'.");
    }

    // ------------------------------------------------------------------
    // Plan
    // ------------------------------------------------------------------

    private static Dictionary<FieldDefinition, WovenField> BuildPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        // In-module type lookup normalizing Cecil's nested-type '/' separator to
        // the '.' the generator's fully-qualified names use.
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                throw new WeaverException(
                    $"ECS field manifest names type '{manifestType.FullName}', but no such type is " +
                    $"defined in assembly '{module.Assembly.Name.Name}'. The generated manifest and the " +
                    "compiled assembly are out of step; rebuild.");
            }

            int[] offsets = ComputeLayout(manifestType.FixedFields);
            for (int i = 0; i < manifestType.FixedFields.Count; i++)
            {
                ManifestField field = manifestType.FixedFields[i];
                if (field.MemberPath.Count != 1)
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, field.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists field '{field.Name}' on '{manifestType.FullName}', " +
                        "but no such instance field exists on the type or its base chain. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (declaring.Module != module)
                {
                    // The field is inherited from a base type in another assembly,
                    // which was woven when that assembly was built. Its blob offset
                    // there may differ from this derived type's layout (derived-first
                    // ordering), so re-weaving here is unsound. Cross-assembly
                    // Cross-assembly inherited fields cannot be re-woven safely;
                    // leave the inherited accessor to serve the base's offset.
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized field '{field.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field's ECS-blob offset in the derived type is not re-woven.");
                    continue;
                }

                (FieldWeaveKind kind, TypeReference? refElement) = ClassifyField(field, definition);
                uint fieldId = CanonicalFieldId(manifestType, field.Name);

                if (plan.TryGetValue(definition, out WovenField? existing))
                {
                    if (existing.Offset != offsets[i] || existing.FieldId != fieldId)
                    {
                        throw new WeaverException(
                            $"serialized field '{declaring.FullName}.{field.Name}' resolves to inconsistent " +
                            $"blob offsets ({existing.Offset} vs {offsets[i]}) across the concrete script types " +
                            "that inherit it. A single baked property offset cannot satisfy a base field " +
                            "whose subclasses reorder the blob; this inheritance shape is not supported.");
                    }

                    continue;
                }

                plan.Add(definition, new WovenField(
                    declaring, definition, offsets[i], field.Size, field.Tag, kind, refElement,
                    field.HasInitializer)
                {
                    FieldId = fieldId,
                });
            }

            // Variable-size dynamic fields carry no repr(C) offset; a woven string
            // is stored by name in native DynamicScriptFields. Only scalar strings
            // are woven at this tier; later native weaving passes handle the
            // remaining dynamic scalar and collection shapes.
            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicScalarKind || dynamicField.ValueTag != DynamicStringTypeTag)
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? locatedString =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (locatedString is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic string field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = locatedString.Value;

                if (definition.FieldType.FullName != StringFullName)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic string (tag {DynamicStringTypeTag}) " +
                        $"but its type is '{definition.FieldType.FullName}', not System.String. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized string field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                plan.Add(definition, new WovenField(
                    declaring, definition, 0, 0, DynamicStringTypeTag, FieldWeaveKind.StringDynamic, null,
                    dynamicField.HasInitializer)
                {
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                });
            }
        }

        return plan;
    }

}
