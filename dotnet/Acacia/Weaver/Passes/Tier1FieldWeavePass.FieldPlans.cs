using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static bool IsSupportedDictionaryKeyTag(byte tag) =>
        ScriptFieldTagContract.IsDynamicScalarTag(tag) || tag == ScriptFieldTagContract.Aggregate;

    private static bool IsDefinedCollectionElementTag(byte tag) => tag <= ScriptFieldTagContract.ReferenceRid;

    private static AggregateRoleCodec? ValidateAggregateRole(
        ModuleDefinition module,
        FieldDefinition field,
        string role,
        byte tag,
        TypeReference compiledType,
        IReadOnlyList<CanonicalAggregateLeaf> layout
    )
    {
        if (tag != ScriptFieldTagContract.Aggregate)
        {
            if (layout.Count != 0)
            {
                throw new WeaverException(
                    $"dynamic collection field '{field.FullName}' supplies a non-empty {role}Layout "
                        + $"for scalar/reference {role} tag {tag}; only aggregate tag "
                        + $"{ScriptFieldTagContract.Aggregate} may carry a flattened role layout."
                );
            }
            return null;
        }

        TypeDefinition? definition = SafeResolve(compiledType);
        if (definition is null || !definition.IsValueType || definition.IsEnum)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks its {role} as aggregate tag "
                    + $"{ScriptFieldTagContract.Aggregate}, but compiled {role} type "
                    + $"'{compiledType.FullName}' is not a struct. Aggregate collection roles require "
                    + "[Serializable] struct types."
            );
        }
        if (!definition.IsSerializable)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks compiled {role} struct "
                    + $"'{compiledType.FullName}' as aggregate tag {ScriptFieldTagContract.Aggregate}, but "
                    + "the type is not [Serializable]."
            );
        }
        if (layout.Count == 0)
        {
            throw new WeaverException(
                $"dynamic collection field '{field.FullName}' marks its {role} as aggregate tag "
                    + $"{ScriptFieldTagContract.Aggregate}, but {role}Layout is empty."
            );
        }

        ValidateAggregateReferenceLayoutContracts(
            module,
            compiledType,
            layout,
            $"dynamic collection field '{field.FullName}' {role}"
        );

        return new AggregateRoleCodec($"{field.Name}_{role}", module.ImportReference(compiledType), layout);
    }

    private static void ValidateScalarCollectionType(
        FieldDefinition field,
        string collectionKind,
        string role,
        byte tag,
        TypeReference compiledType
    )
    {
        if (tag > ScriptFieldTagContract.MaxDynamicScalarTag)
        {
            return;
        }
        byte? compiledTag = ScalarTagForType(compiledType);
        if (compiledTag is null || compiledTag.Value != tag)
        {
            throw new WeaverException(
                $"dynamic {collectionKind} field '{field.FullName}' carries {role} tag {tag}, but its "
                    + $"compiled {role} type '{compiledType.FullName}' maps to "
                    + $"{(compiledTag is null ? $"no supported scalar {role} tag" : $"tag {compiledTag.Value}")}. "
                    + "The source generator and the compiled assembly are out of step; rebuild."
            );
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

        // An engine mask is one uint, so its bytes move under the uint tag as an enum's do.
        if (
            resolved is { IsValueType: true }
            && ScriptFieldTagContract.IsU32MaskTypeName(resolved.FullName)
            && string.Equals(resolved.Module.Assembly.Name.Name, EngineAssemblyName, StringComparison.Ordinal)
        )
        {
            return ScriptFieldTagContract.U32;
        }

        return type.FullName switch
        {
            "System.Single" => ScriptFieldTagContract.F32,
            "System.Int32" => ScriptFieldTagContract.I32,
            "System.Boolean" => ScriptFieldTagContract.Bool,
            "System.Double" => ScriptFieldTagContract.F64,
            "System.Int64" => ScriptFieldTagContract.I64,
            "System.Int16" => ScriptFieldTagContract.I16,
            "System.UInt32" => ScriptFieldTagContract.U32,
            "System.UInt64" => ScriptFieldTagContract.U64,
            "System.Numerics.Vector2" => ScriptFieldTagContract.Vector2,
            "System.Numerics.Vector3" => ScriptFieldTagContract.Vector3,
            "System.Numerics.Vector4" => ScriptFieldTagContract.Vector4,
            "System.Numerics.Quaternion" => ScriptFieldTagContract.Quaternion,
            "System.Byte" => ScriptFieldTagContract.U8,
            StringFullName => ScriptFieldTagContract.String,
            "System.SByte" => ScriptFieldTagContract.I8,
            "System.UInt16" => ScriptFieldTagContract.U16,
            "System.Char" => ScriptFieldTagContract.Char,
            _ => null,
        };
    }

    private static Dictionary<FieldDefinition, WovenSetField> BuildSetPlan(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> manifestTypes
    )
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenSetField>();
        foreach (CanonicalTypeMetadata manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                continue;
            }

            foreach (CanonicalDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != ScriptFieldTagContract.DynamicSetKind)
                {
                    continue;
                }

                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic set field '{manifestType.FullName}.{dynamicField.Name}' carries unsupported "
                            + $"element tag {dynamicField.ElementTag}; the source generator and weaver are out of step."
                    );
                }

                (TypeDefinition declaring, FieldDefinition definition)? located = LocateField(
                    scriptType,
                    dynamicField.MemberPath[0]
                );
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic set field '{dynamicField.Name}' on "
                            + $"'{manifestType.FullName}', but no such instance field exists on the type or its "
                            + "base chain. The generated manifest and the compiled assembly are out of step; rebuild."
                    );
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;
                if (
                    definition.FieldType is not GenericInstanceType setType
                    || setType.ElementType.FullName != HashSetOpenTypeFullName
                    || setType.GenericArguments.Count != 1
                )
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic set (kind "
                            + $"{ScriptFieldTagContract.DynamicSetKind}) but its type is "
                            + $"'{definition.FieldType.FullName}', not a HashSet<T>. The generated "
                            + "manifest and compiled assembly are out of step; rebuild."
                    );
                }

                if (declaring.Module != module)
                {
                    throw CrossAssemblyFieldError(manifestType.FullName, dynamicField.Name, declaring);
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(setType.GenericArguments[0]);
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module,
                    definition,
                    "element",
                    dynamicField.ElementTag,
                    elementType,
                    dynamicField.ElementLayout
                );
                if (dynamicField.ElementTag <= ScriptFieldTagContract.MaxDynamicScalarTag)
                {
                    byte? compiledElementTag = ScalarTagForType(elementType);
                    if (compiledElementTag is null || compiledElementTag.Value != dynamicField.ElementTag)
                    {
                        string elementTagDetail = compiledElementTag is null
                            ? "no supported scalar element tag"
                            : $"tag {compiledElementTag.Value}";
                        throw new WeaverException(
                            $"dynamic set field '{definition.FullName}' carries element tag "
                                + $"{dynamicField.ElementTag}, but its compiled element type '{elementType.FullName}' "
                                + $"maps to {elementTagDetail}. "
                                + "The source generator and the compiled assembly are out of step; rebuild."
                        );
                    }
                }
                (ElementMarshalKind elementKind, TypeReference _) = ClassifyElement(
                    dynamicField.ElementTag,
                    elementType,
                    definition,
                    dynamicField.ReferenceContract
                );
                var woven = new WovenSetField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    dynamicField.HasInitializer
                )
                {
                    AggregateCodec = aggregateCodec,
                    FieldId = manifestType.FieldIds[dynamicField.Name],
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
        CanonicalFixedField field,
        FieldDefinition definition,
        TypeReference? effectiveFieldType = null
    )
    {
        TypeReference compiledFieldType = effectiveFieldType ?? definition.FieldType;
        if (ScriptFieldTagContract.IsValueTag(field.TypeTag))
        {
            byte? compiledTag = ScalarTagForType(compiledFieldType);
            if (compiledTag != field.TypeTag)
            {
                throw new WeaverException(
                    $"fixed field '{definition.FullName}' carries tag {field.TypeTag}, but compiled type "
                        + $"'{compiledFieldType.FullName}' maps to "
                        + $"{(compiledTag is null ? "no supported fixed scalar tag" : $"tag {compiledTag.Value}")}. "
                        + "The source generator and compiled assembly are out of step; rebuild."
                );
            }
            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.Value, null);
        }

        if (field.TypeTag == ScriptFieldTagContract.AssetRef)
        {
            if (
                compiledFieldType is not GenericInstanceType asset
                || !IsExactEngineType(asset.ElementType, AssetRefOpenTypeName)
                || asset.GenericArguments.Count != 1
            )
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as an asset reference "
                        + $"(tag {ScriptFieldTagContract.AssetRef}) but its type is "
                        + $"'{compiledFieldType.FullName}', not an AssetRef<T>. The generated manifest and the "
                        + "compiled assembly are out of step; rebuild."
                );
            }

            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.AssetRef, asset.GenericArguments[0]);
        }

        if (field.TypeTag == ScriptFieldTagContract.WorldRef)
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
                $"field '{definition.FullName}' is tagged as a world reference "
                    + $"(tag {ScriptFieldTagContract.WorldRef}) but its type '{compiledFieldType.FullName}' "
                    + "is neither a Node nor a Component. The generated manifest and the compiled assembly "
                    + "are out of step; rebuild."
            );
        }

        if (field.TypeTag == ScriptFieldTagContract.ReferenceRid)
        {
            if (compiledFieldType.IsValueType || compiledFieldType is ByReferenceType)
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as a serialized reference RID (tag "
                        + $"{ScriptFieldTagContract.ReferenceRid}) but its compiled type "
                        + $"'{compiledFieldType.FullName}' is not a reference type. The generated manifest "
                        + "and the compiled assembly are out of step; rebuild."
                );
            }

            TypeDefinition? declaredType = SafeResolve(compiledFieldType);
            if (
                field.ReferenceContract is null
                || declaredType is null
                || !string.Equals(
                    CanonicalClosedCecilTypeName(compiledFieldType),
                    field.ReferenceContract.DeclaredType,
                    StringComparison.Ordinal
                )
            )
            {
                throw new WeaverException(
                    $"field '{definition.FullName}' is tagged as a serialized reference RID, but its "
                        + $"compiled type '{compiledFieldType.FullName}' does not match manifest contract "
                        + $"'{field.ReferenceContract?.DeclaredType ?? "<missing>"}'. The generated manifest "
                        + "and the compiled assembly are out of step; rebuild."
                );
            }

            ValidateFixedStorageShape(field, definition.FullName);
            return (FieldWeaveKind.SerializedReference, compiledFieldType);
        }

        throw new WeaverException(
            $"field '{definition.FullName}' carries unknown ECS type tag {field.TypeTag}; the source generator "
                + "and the weaver are out of step."
        );
    }

    private static void ValidateFixedStorageShape(CanonicalFixedField field, string site)
    {
        if (!ScriptFieldTagContract.TryGetFixedLayout(field.TypeTag, out int expectedSize, out int expectedAlign))
        {
            throw new WeaverException($"fixed field '{site}' carries unsupported storage tag {field.TypeTag}.");
        }
        if (field.Size != expectedSize || field.Align != expectedAlign)
        {
            throw new WeaverException(
                $"fixed field '{site}' carries size/align {field.Size}/{field.Align} for tag "
                    + $"{field.TypeTag}, but the compiled storage contract requires "
                    + $"{expectedSize}/{expectedAlign}. The source generator and compiled "
                    + "assembly are out of step; rebuild."
            );
        }
    }

    /// <summary>
    /// True when <paramref name="type"/> is, or derives from, the type named
    /// <paramref name="baseFullName"/>. Node subtypes (Node2D/Node3D) and every
    /// Component subclass resolve through their base chain.
    /// </summary>
    private static bool InheritsFrom(TypeReference type, string baseFullName)
    {
        for (TypeDefinition? current = SafeResolve(type); current is not null; current = SafeResolve(current.BaseType))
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
