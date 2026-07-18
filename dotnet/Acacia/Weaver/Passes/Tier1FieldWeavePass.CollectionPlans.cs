using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    private static (TypeDefinition, FieldDefinition)? LocateField(TypeDefinition start, string name)
    {
        for (TypeDefinition? type = start;
             type is not null && !IsExactEngineType(type, AcaciaScriptFullName);)
        {
            FieldDefinition? field = type.Fields.FirstOrDefault(f => f.Name == name && !f.IsStatic);
            if (field is not null)
            {
                return (type, field);
            }

            type = type.BaseType?.Resolve();
        }

        return null;
    }

    // ------------------------------------------------------------------
    // Array plan
    // ------------------------------------------------------------------

    /// <summary>
    /// Collect the single-dimension array fields to weave (kind 1 with a woven
    /// scalar or string element tag). Each becomes native-storage-backed element
    /// accessors; the backing array field is removed and its element loads/stores,
    /// length reads, and whole-array assignments are rewritten to forwarders.
    /// </summary>
    private static Dictionary<FieldDefinition, WovenArrayField> BuildArrayPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenArrayField>();
        foreach (ManifestType manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                // BuildPlan already validated every manifest type resolves; a value
                // weave (or none) may still list array-only dynamic fields here.
                continue;
            }

            foreach (ManifestDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (dynamicField.Kind != DynamicArrayKind)
                {
                    continue;
                }
                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic array field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported element tag {dynamicField.ElementTag}; the source generator and " +
                        "weaver are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic array field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (definition.FieldType is not ArrayType arrayType || arrayType.Rank != 1)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic array (kind {DynamicArrayKind}) " +
                        $"but its type is '{definition.FieldType.FullName}', not a single-dimension array. The " +
                        "generated manifest and the compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized array field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(arrayType.ElementType);
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module, definition, "element", dynamicField.ElementTag, elementType,
                    dynamicField.ElementLayout);
                ValidateScalarCollectionType(
                    definition, "array", "element", dynamicField.ElementTag, elementType);
                (ElementMarshalKind elementKind, TypeReference refTypeArg) =
                    ClassifyElement(
                        dynamicField.ElementTag,
                        elementType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenArrayField(
                    declaring,
                    definition,
                    dynamicField.ElementTag,
                    elementType,
                    elementKind,
                    module.ImportReference(refTypeArg),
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

    // ------------------------------------------------------------------
    // List plan
    // ------------------------------------------------------------------

    /// <summary>
    /// Collect the <c>List&lt;T&gt;</c> fields to weave (kind 2 with a woven scalar or
    /// string element tag). Each becomes a live <c>AcaciaScriptList&lt;T&gt;</c> view
    /// over native storage; the backing list field is removed and its member calls,
    /// <c>foreach</c>, and whole-list assignments are rewritten onto the view.
    /// </summary>
    private static Dictionary<FieldDefinition, WovenListField> BuildListPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenListField>();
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
                if (dynamicField.Kind != DynamicListKind)
                {
                    continue;
                }
                if (!IsDefinedCollectionElementTag(dynamicField.ElementTag))
                {
                    throw new WeaverException(
                        $"dynamic list field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported element tag {dynamicField.ElementTag}; the source generator and " +
                        "weaver are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic list field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (definition.FieldType is not GenericInstanceType listType ||
                    listType.ElementType.FullName != ListOpenTypeFullName ||
                    listType.GenericArguments.Count != 1)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic list (kind {DynamicListKind}) " +
                        $"but its type is '{definition.FieldType.FullName}', not a List<T>. The generated " +
                        "manifest and the compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized list field '{dynamicField.Name}' from '{declaring.FullName}' in another " +
                        "assembly; cross-assembly inherited field weaving is not yet supported, so this " +
                        "field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference elementType = module.ImportReference(listType.GenericArguments[0]);
                AggregateRoleCodec? aggregateCodec = ValidateAggregateRole(
                    module, definition, "element", dynamicField.ElementTag, elementType,
                    dynamicField.ElementLayout);
                ValidateScalarCollectionType(
                    definition, "list", "element", dynamicField.ElementTag, elementType);
                (ElementMarshalKind elementKind, TypeReference _) =
                    ClassifyElement(
                        dynamicField.ElementTag,
                        elementType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenListField(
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

    // ------------------------------------------------------------------
    // Dictionary / set plans
    // ------------------------------------------------------------------

    private static Dictionary<FieldDefinition, WovenDictionaryField> BuildDictionaryPlan(
        WeaveContext context, ModuleDefinition module, List<ManifestType> manifestTypes)
    {
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenDictionaryField>();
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
                if (dynamicField.Kind != DynamicDictionaryKind)
                {
                    continue;
                }

                if (!IsSupportedDictionaryKeyTag(dynamicField.KeyTag))
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported key tag {dynamicField.KeyTag}; dictionary keys must be scalar, enum, " +
                        "string, or aggregate struct values.");
                }

                if (!IsDefinedCollectionElementTag(dynamicField.ValueTag))
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{manifestType.FullName}.{dynamicField.Name}' carries " +
                        $"unsupported value tag {dynamicField.ValueTag}; the source generator and weaver " +
                        "are out of step.");
                }

                (TypeDefinition declaring, FieldDefinition definition)? located =
                    LocateField(scriptType, dynamicField.MemberPath[0]);
                if (located is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic dictionary field '{dynamicField.Name}' on " +
                        $"'{manifestType.FullName}', but no such instance field exists on the type or its " +
                        "base chain. The generated manifest and the compiled assembly are out of step; rebuild.");
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;
                if (definition.FieldType is not GenericInstanceType dictionaryType ||
                    dictionaryType.ElementType.FullName != DictionaryOpenTypeFullName ||
                    dictionaryType.GenericArguments.Count != 2)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic dictionary (kind " +
                        $"{DynamicDictionaryKind}) but its type is '{definition.FieldType.FullName}', not a " +
                        "Dictionary<TKey,TValue>. The generated manifest and compiled assembly are out of step; rebuild.");
                }

                if (declaring.Module != module)
                {
                    context.Diagnostics.Add(
                        $"Acacia.Weaver : warning ACACIAWEAVE011 : script '{manifestType.FullName}' inherits " +
                        $"serialized dictionary field '{dynamicField.Name}' from '{declaring.FullName}' in " +
                        "another assembly; cross-assembly inherited field weaving is not yet supported, so " +
                        "this field is not re-woven.");
                    continue;
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                TypeReference keyType = module.ImportReference(dictionaryType.GenericArguments[0]);
                TypeReference valueType = module.ImportReference(dictionaryType.GenericArguments[1]);
                AggregateRoleCodec? keyAggregateCodec = ValidateAggregateRole(
                    module, definition, "key", dynamicField.KeyTag, keyType, dynamicField.KeyLayout);
                AggregateRoleCodec? valueAggregateCodec = ValidateAggregateRole(
                    module, definition, "value", dynamicField.ValueTag, valueType,
                    dynamicField.ValueLayout);
                if (dynamicField.ElementLayout.Count != 0)
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{definition.FullName}' supplies elementLayout; " +
                        "dictionary aggregate metadata belongs in keyLayout/valueLayout.");
                }

                byte? compiledKeyTag = ScalarTagForType(keyType);
                if (dynamicField.KeyTag != AggregateCollectionTypeTag &&
                    (compiledKeyTag is null || compiledKeyTag.Value != dynamicField.KeyTag))
                {
                    throw new WeaverException(
                        $"dynamic dictionary field '{definition.FullName}' carries key tag " +
                        $"{dynamicField.KeyTag}, but its compiled key type '{keyType.FullName}' maps to " +
                        $"{(compiledKeyTag is null ? "no supported scalar key tag" : $"tag {compiledKeyTag.Value}")}. " +
                        "The source generator and the compiled assembly are out of step; rebuild.");
                }
                if (dynamicField.ValueTag <= MaxDynamicScalarTag)
                {
                    byte? compiledValueTag = ScalarTagForType(valueType);
                    if (compiledValueTag is null || compiledValueTag.Value != dynamicField.ValueTag)
                    {
                        throw new WeaverException(
                            $"dynamic dictionary field '{definition.FullName}' carries value tag " +
                            $"{dynamicField.ValueTag}, but its compiled value type '{valueType.FullName}' maps to " +
                            $"{(compiledValueTag is null ? "no supported scalar value tag" : $"tag {compiledValueTag.Value}")}. " +
                            "The source generator and the compiled assembly are out of step; rebuild.");
                    }
                }
                (ElementMarshalKind keyKind, TypeReference _) =
                    ClassifyElement(dynamicField.KeyTag, keyType, definition);
                (ElementMarshalKind valueKind, TypeReference _) =
                    ClassifyElement(
                        dynamicField.ValueTag,
                        valueType,
                        definition,
                        dynamicField.ReferenceContract);
                var woven = new WovenDictionaryField(
                    declaring,
                    definition,
                    dynamicField.KeyTag,
                    dynamicField.ValueTag,
                    keyType,
                    valueType,
                    keyKind,
                    valueKind,
                    dynamicField.HasInitializer)
                {
                    KeyAggregateCodec = keyAggregateCodec,
                    ValueAggregateCodec = valueAggregateCodec,
                    FieldId = CanonicalFieldId(manifestType, dynamicField.Name),
                };
                plan.Add(definition, woven);
            }
        }

        return plan;
    }

}
