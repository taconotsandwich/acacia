using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static bool IsSupportedDictionaryKeyTag(byte tag)
        => tag <= 16 || tag == AggregateCollectionTypeTag;

    private static bool IsDefinedCollectionElementTag(byte tag)
        => tag <= SerializedReferenceRidTypeTag;

    private static AggregateRoleCodec? ValidateAggregateRole(
        ModuleDefinition module,
        FieldDefinition field,
        string role,
        byte tag,
        TypeReference compiledType,
        IReadOnlyList<ManifestLayoutLeaf> layout)
    {
        if (tag != AggregateCollectionTypeTag)
        {
            if (layout.Count != 0)
            {
                throw new WeaverException(
                    $"dynamic collection field '{field.FullName}' supplies a non-empty {role}Layout " +
                    $"for scalar/reference {role} tag {tag}; only aggregate tag " +
                    $"{AggregateCollectionTypeTag} may carry a flattened role layout.");
            }
            return null;
        }

        TypeDefinition? definition = SafeResolve(compiledType);
        if (definition is null || !definition.IsValueType || definition.IsEnum)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks its {role} as aggregate tag " +
                $"{AggregateCollectionTypeTag}, but compiled {role} type '{compiledType.FullName}' is " +
                "not a struct. Aggregate collection roles require [Serializable] struct types.");
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks compiled {role} struct " +
                $"'{compiledType.FullName}' as aggregate tag {AggregateCollectionTypeTag}, but the type " +
                "is not [Serializable].");
        }
        if (layout.Count == 0)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks its {role} as aggregate tag " +
                $"{AggregateCollectionTypeTag}, but {role}Layout is empty.");
        }

        ValidateAggregateReferenceLayoutContracts(
            module,
            compiledType,
            layout,
            $"dynamic collection field '{field.FullName}' {role}");

        return new AggregateRoleCodec(
            $"{field.Name}_{role}", module.ImportReference(compiledType), layout);
    }

    private static void ValidateScalarCollectionType(
        FieldDefinition field,
        string collectionKind,
        string role,
        byte tag,
        TypeReference compiledType)
    {
        if (tag > MaxDynamicScalarTag)
        {
            return;
        }
        byte? compiledTag = ScalarTagForType(compiledType);
        if (compiledTag is null || compiledTag.Value != tag)
        {
            throw new WeaverException(
                $"dynamic {collectionKind} field '{field.FullName}' carries {role} tag {tag}, but its " +
                $"compiled {role} type '{compiledType.FullName}' maps to " +
                $"{(compiledTag is null ? $"no supported scalar {role} tag" : $"tag {compiledTag.Value}")}. " +
                "The source generator and the compiled assembly are out of step; rebuild.");
        }
    }

    private static byte? ScalarTagForType(TypeReference type)
    {
        TypeDefinition? resolved = SafeResolve(type);
        if (resolved?.IsEnum == true)
        {
            FieldDefinition? underlying = resolved.Fields.FirstOrDefault(f => f.Name == "value__");
            return underlying is null ? null : ScalarTagForType(underlying.FieldType);
        }

        return type.FullName switch
        {
            "System.Single" => 0,
            "System.Int32" => 1,
            "System.Boolean" => 2,
            "System.Double" => 3,
            "System.Int64" => 4,
            "System.Int16" => 5,
            "System.UInt32" => 6,
            "System.UInt64" => 7,
            "System.Numerics.Vector2" => 8,
            "System.Numerics.Vector3" => 9,
            "System.Numerics.Vector4" => 10,
            "System.Numerics.Quaternion" => 11,
            "System.Byte" => 12,
            StringFullName => 13,
            "System.SByte" => 14,
            "System.UInt16" => 15,
            "System.Char" => 16,
            _ => null,
        };
    }

    private static Dictionary<FieldDefinition, WovenSetField> BuildSetPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenSetField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                continue;
            }

            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicSetKind)
                {
                    continue;
                }

                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic set field '{manifestType.FullName}.{dynamicField.Name}' carries unsupported " +
                        $"element tag {dynamicField.ElementTag}; the source generator and weaver are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic set field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;
                if (definition.FieldType is not GenericInstanceType setType ||
                    setType.ElementType.FullName != HashSetOpenTypeFullName ||
                    setType.GenericArguments.Count != 1)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic set (kind {DynamicSetKind}) " +
                        $"but its type is '{definition.FieldType.FullName}', not a HashSet<T>. The generated " +
                        "manifest and compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized set field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this field " +
                        "is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(setType.GenericArguments[0]);
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module, definition, "element", dynamicField.ElementTag, elementType,
                    dynamicField.ElementLayout);
                if (dynamicField.ElementTag <= MaxDynamicScalarTag)
                {
                    byte? compiledElementTag = ScalarTagForType(elementType);
                    if (compiledElementTag is null || compiledElementTag.Value != dynamicField.ElementTag)
                    {
                        throw new WeaverException(
                            $"dynamic set field '{definition.FullName}' carries element tag " +
                            $"{dynamicField.ElementTag}, but its compiled element type '{elementType.FullName}' maps to " +
                            $"{(compiledElementTag is null ? "no supported scalar element tag" : $"tag {compiledElementTag.Value}")}. " +
                            "The source generator and the compiled assembly are out of step; rebuild.");
                    }
                }
                (ElementMarshalKind elementKind, TypeReference _) =
                    ClassifyElement(
                        dynamicField.ElementTag,
                        elementType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenSetField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    dynamicField.HasInitializer)
                {
                    AggregateCodec = aggregateCodec,
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                };
                plan.Add(definition, woven);
            }
        }

        return plan;
    }

    /// <summary>
    /// Map a manifest fixed field to its blob-storage kind, cross-checking the
    /// generator's type tag against the compiled field type. The asset-vs-world
    /// split comes from the tag (17 vs 18); the node-vs-component split (both tag
    /// 18) and every generic argument come from Cecil, since the manifest does not
    /// record it. A tag/type disagreement is a loud generator/assembly skew.
    /// </summary>
    private static (FieldWeaveKind, TypeReference?) ClassifyField(
        ManifestField field,
        FieldDefinition definition,
        TypeReference? effectiveFieldType = null)
    {
        TypeReference compiledFieldType = effectiveFieldType ?? definition.FieldType;
        if (field.Tag <= MaxCoreValueTypeTag ||
            field.Tag is >= FirstExtendedValueTypeTag and <= LastExtendedValueTypeTag)
        {
            byte? compiledTag = ScalarTagForType(compiledFieldType);
            if (compiledTag != field.Tag)
            {
                throw new WeaverException(
                    $"fixed field '{definition.FullName}' carries tag {field.Tag}, but compiled type " +
                    $"'{compiledFieldType.FullName}' maps to " +
                    $"{(compiledTag is null ? "no supported fixed scalar tag" : $"tag {compiledTag.Value}")}. " +
                    "The source generator and compiled assembly are out of step; rebuild.");
            }
            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.Value, null);
        }

        if (field.Tag == AssetRefTypeTag)
        {
            if (compiledFieldType is not GenericInstanceType asset ||
                !IsExactEngineType(asset.ElementType, AssetRefOpenTypeName) ||
                asset.GenericArguments.Count != 1)
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as an asset reference (tag {AssetRefTypeTag}) " +
                    $"but its type is '{compiledFieldType.FullName}', not an AssetRef<T>. The generated " +
                    "manifest and the compiled assembly are out of step; rebuild.");
            }

            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.AssetRef, asset.GenericArguments[0]);
        }

        if (field.Tag == WorldRefTypeTag)
        {
            if (InheritsFrom(compiledFieldType, NodeFullName))
            {
                ValidateFixedStorageShape(field, definition.FullName);
                return (FieldWeaveKind.NodeRef, compiledFieldType);
            }

            if (InheritsFrom(compiledFieldType, ComponentFullName))
            {
                ValidateFixedStorageShape(field, definition.FullName);
                return (FieldWeaveKind.ComponentRef, compiledFieldType);
            }

            throw new WeaverException(
                $"field '{definition.FullName}' is tagged as a world reference (tag {WorldRefTypeTag}) but its " +
                $"type '{compiledFieldType.FullName}' is neither a Node nor a Component. The generated " +
                "manifest and the compiled assembly are out of step; rebuild.");
        }

        if (field.Tag == SerializedReferenceRidTypeTag)
        {
            if (compiledFieldType.IsValueType || compiledFieldType is ByReferenceType)
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as a serialized reference RID (tag " +
                    $"{SerializedReferenceRidTypeTag}) but its compiled type " +
                    $"'{compiledFieldType.FullName}' is not a reference type. The generated manifest " +
                    "and the compiled assembly are out of step; rebuild.");
            }

            TypeDefinition? declaredType = SafeResolve(compiledFieldType);
            if (field.ReferenceContract is null || declaredType is null ||
                !string.Equals(
                    CanonicalClosedCecilTypeName(compiledFieldType),
                    field.ReferenceContract.DeclaredType,
                    StringComparison.Ordinal))
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as a serialized reference RID, but its " +
                    $"compiled type '{compiledFieldType.FullName}' does not match manifest contract " +
                    $"'{field.ReferenceContract?.DeclaredType ?? "<missing>"}'. The generated manifest " +
                    "and the compiled assembly are out of step; rebuild.");
            }

            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.SerializedReference, compiledFieldType);
        }

        throw new WeaverException(
            $"field '{definition.FullName}' carries unknown ECS type tag {field.Tag}; the source generator " +
            "and the weaver are out of step.");
    }

    private static void ValidateFixedStorageShape(ManifestField field, string site)
    {
        (int ExpectedSize, int ExpectedAlign) expected = field.Tag switch
        {
            0 or 1 or 6 => (4, 4),
            2 or 12 or 14 => (1, 1),
            3 or 4 or 7 => (8, 8),
            5 or 15 or 16 => (2, 2),
            8 => (8, 4),
            9 => (12, 4),
            10 or 11 => (16, 4),
            AssetRefTypeTag or WorldRefTypeTag => (16, 1),
            SerializedReferenceRidTypeTag => (8, 8),
            _ => throw new WeaverException(
                $"fixed field '{site}' carries unsupported storage tag {field.Tag}.")
        };
        if (field.Size != expected.ExpectedSize || field.Align != expected.ExpectedAlign)
        {
            throw new WeaverException(
                $"fixed field '{site}' carries size/align {field.Size}/{field.Align} for tag " +
                $"{field.Tag}, but the compiled storage contract requires " +
                $"{expected.ExpectedSize}/{expected.ExpectedAlign}. The source generator and compiled " +
                "assembly are out of step; rebuild.");
        }
    }

    /// <summary>
    /// True when <paramref name="type"/> is, or derives from, the type named
    /// <paramref name="baseFullName"/>. Node subtypes (Node2D/Node3D) and every
    /// Component subclass resolve through their base chain.
    /// </summary>
    private static bool InheritsFrom(TypeReference type, string baseFullName)
    {
        for (TypeDefinition? current = SafeResolve(type);
             current is not null;
             current = SafeResolve(current.BaseType))
        {
            if (IsExactEngineType(current, baseFullName))
            {
                return true;
            }
        }

        return false;
    }

    // ------------------------------------------------------------------
    // Property synthesis
    // ------------------------------------------------------------------

}
