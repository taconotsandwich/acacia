using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static List<FixedNativeFieldInfo> CollectFixedNativeFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            ReferenceModelBuilder? referenceBuilder = null,
            bool baseFirst = false)
        {
            List<FixedNativeFieldInfo> fixedNativeFields = new List<FixedNativeFieldInfo>();
            HashSet<string> seenNames = new HashSet<string>();
            foreach (INamedTypeSymbol current in SerializableOwnerHierarchy(symbol, baseFirst))
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (!seenNames.Add(field.Name))
                        continue;

                    // [NonSerialized] -> excluded from everything
                    if (HasAttribute(field, "NonSerializedAttribute"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");
                    bool useAccessor = RequiresFieldAccessor(field);

                    // Not serialized: non-public without [SerializeField]. Inherited non-public fields
                    // must be protected so generated partial accessors on the derived script can reach them.
                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else if (!isPublic && !hasSerializeField)
                    {
                        continue;
                    }

                    ReferenceContractInfo? referenceContract =
                        referenceBuilder?.AnalyzeField(field);
                    if (HasReferenceAttribute(field) && referenceContract == null)
                        continue;

                    if (referenceContract == null &&
                        field.Type is INamedTypeSymbol aggregateType &&
                        IsSerializableAggregateType(field.Type))
                    {
                        if (TryAnalyzeAggregateType(
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> aggregateLeaves,
                            out _,
                            referenceBuilder))
                        {
                            IReadOnlyDictionary<string, FieldDefaultInfo> defaults =
                                GetAggregateLeafDefaults(field, aggregateLeaves, compilation);
                            foreach (AggregateLeafInfo leaf in aggregateLeaves)
                            {
                                bool isDirectReferenceLeaf =
                                    leaf.FieldInfo.ReferenceContract != null &&
                                    IsDirectReferenceFieldType(leaf.Field.Type);
                                if (!IsFixedNativeField(leaf.Field) && !isDirectReferenceLeaf)
                                    continue;
                                string[] memberPath = new[] { field.Name }
                                    .Concat(leaf.RelativePath)
                                    .ToArray();
                                string canonicalName = string.Join(".", memberPath);
                                FieldDefaultInfo leafDefault = defaults[string.Join(".", leaf.RelativePath)];
                                FixedNativeFieldInfo? flattened = CreateFixedNativeFieldInfo(
                                    leaf.Field,
                                    canonicalName,
                                    memberPath,
                                    leafDefault,
                                    useAccessor: false,
                                    referenceContract: isDirectReferenceLeaf
                                        ? leaf.FieldInfo.ReferenceContract
                                        : null);
                                if (flattened != null)
                                    fixedNativeFields.Add(flattened);
                            }
                        }
                        continue;
                    }

                    FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);

                    ReferenceContractInfo? fixedReferenceContract =
                        referenceContract != null && IsDirectReferenceFieldType(field.Type)
                            ? referenceContract
                            : null;
                    FixedNativeFieldInfo? directNative = CreateFixedNativeFieldInfo(
                        field,
                        field.Name,
                        new[] { field.Name },
                        fieldDefault,
                        useAccessor,
                        fixedReferenceContract);
                    if (directNative != null)
                    {
                        fixedNativeFields.Add(directNative);
                        continue;
                    }

                    // Variable-size fields are handled by CollectDynamicFields; unsupported
                    // fields are caught by the violation checker.
                }
            }
            return fixedNativeFields;
        }

        private static FixedNativeFieldInfo? CreateFixedNativeFieldInfo(
            IFieldSymbol field,
            string name,
            IReadOnlyList<string> memberPath,
            FieldDefaultInfo fieldDefault,
            bool useAccessor,
            ReferenceContractInfo? referenceContract = null)
        {
            string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);

            if (referenceContract != null && IsDirectReferenceFieldType(field.Type))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "reference",
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: "null",
                    memberPath: memberPath,
                    referenceContract: referenceContract,
                    referenceTypeName: codeTypeName);
            }

            if (TryGetAssetRefType(field.Type, out _, out _))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "assetRef",
                    assetRefTypeName: codeTypeName,
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            if (IsNodeType(field.Type))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "nodeRef",
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            if (field.Type is INamedTypeSymbol componentType && InheritsFrom(componentType, "Component"))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "componentRef",
                    refComponentTypeName: codeTypeName,
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            if (field.Type.TypeKind == TypeKind.Enum && field.Type is INamedTypeSymbol enumType &&
                enumType.EnumUnderlyingType != null)
            {
                string underlyingName = enumType.EnumUnderlyingType
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                if (SupportedFixedNativeTypes.TryGetValue(underlyingName, out string? mappedName))
                {
                    return new FixedNativeFieldInfo(
                        name,
                        mappedName,
                        codeTypeName,
                        isEnum: true,
                        useAccessor: useAccessor,
                        hasInitializer: fieldDefault.HasInitializer,
                        defaultValueJson: fieldDefault.DefaultValueJson,
                        memberPath: memberPath);
                }
            }

            if (SupportedFixedNativeTypes.TryGetValue(fullTypeName, out string? mapped))
            {
                return new FixedNativeFieldInfo(
                    name,
                    mapped,
                    useAccessor: useAccessor,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath);
            }

            return null;
        }

        private static List<SerializableFieldInfo> CollectDynamicFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            ReferenceModelBuilder? referenceBuilder = null,
            bool baseFirst = false)
        {
            List<SerializableFieldInfo> dynamicFields = new List<SerializableFieldInfo>();
            HashSet<string> seenNames = new HashSet<string>();
            foreach (INamedTypeSymbol current in SerializableOwnerHierarchy(symbol, baseFirst))
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (!seenNames.Add(field.Name))
                        continue;

                    if (HasAttribute(field, "NonSerializedAttribute"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");

                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else if (!isPublic && !hasSerializeField)
                    {
                        continue;
                    }

                    ReferenceContractInfo? referenceContract =
                        referenceBuilder?.AnalyzeField(field);
                    if (HasReferenceAttribute(field) && referenceContract == null)
                        continue;

                    if (referenceContract == null &&
                        field.Type is INamedTypeSymbol aggregateType &&
                        IsSerializableAggregateType(field.Type))
                    {
                        if (TryAnalyzeAggregateType(
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> aggregateLeaves,
                            out _,
                            referenceBuilder))
                        {
                            IReadOnlyDictionary<string, FieldDefaultInfo> defaults =
                                GetAggregateLeafDefaults(field, aggregateLeaves, compilation);
                            foreach (AggregateLeafInfo leaf in aggregateLeaves)
                            {
                                if (IsFixedNativeField(leaf.Field))
                                    continue;
                                string[] memberPath = new[] { field.Name }
                                    .Concat(leaf.RelativePath)
                                    .ToArray();
                                string canonicalName = string.Join(".", memberPath);
                                string leafCodeTypeName = leaf.Field.Type.ToDisplayString(
                                    SymbolDisplayFormat.FullyQualifiedFormat);
                                string leafFullTypeName = leaf.Field.Type.ToDisplayString(ClrTypeFormat)
                                    .Replace("global::", string.Empty);
                                SerializableFieldInfo? flattened = ClassifySerializableField(
                                    canonicalName,
                                    leafCodeTypeName,
                                    leafFullTypeName,
                                    leaf.Field.Type,
                                    useAccessor: false,
                                    depth: 0,
                                    referenceContract: leaf.FieldInfo.ReferenceContract,
                                    referenceBuilder: referenceBuilder);
                                if (flattened == null || !IsNativeBackedDynamicField(flattened))
                                    continue;
                                FieldDefaultInfo leafDefault = defaults[string.Join(".", leaf.RelativePath)];
                                flattened.SetMemberPath(memberPath);
                                flattened.SetDefaultValue(
                                    leafDefault.HasInitializer,
                                    leafDefault.DefaultValueJson,
                                    leafDefault.DescriptorDefaultValueJson);
                                dynamicFields.Add(flattened);
                            }
                        }
                        continue;
                    }

                    if (IsFixedNativeField(field))
                        continue;

                    string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                        .Replace("global::", string.Empty);

                    SerializableFieldInfo? info = ClassifySerializableField(
                        field.Name,
                        codeTypeName,
                        fullTypeName,
                        field.Type,
                        useAccessor: RequiresFieldAccessor(field),
                        referenceContract: referenceContract,
                        referenceBuilder: referenceBuilder);
                    if (info != null && IsNativeBackedDynamicField(info))
                    {
                        FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);
                        info.SetDefaultValue(
                            fieldDefault.HasInitializer,
                            fieldDefault.DefaultValueJson,
                            fieldDefault.DescriptorDefaultValueJson);
                        dynamicFields.Add(info);
                    }
                }
            }
            return dynamicFields;
        }

        private static List<AggregateFieldInfo> CollectAggregateFields(
            INamedTypeSymbol symbol,
            ReferenceModelBuilder? referenceBuilder = null,
            bool baseFirst = false)
        {
            var aggregateFields = new List<AggregateFieldInfo>();
            var seenPaths = new HashSet<string>(StringComparer.Ordinal);
            var seenNames = new HashSet<string>();
            foreach (INamedTypeSymbol current in SerializableOwnerHierarchy(symbol, baseFirst))
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (IFieldSymbol field in current.GetMembers().OfType<IFieldSymbol>())
                {
                    if (field.IsStatic || field.IsConst || !seenNames.Add(field.Name))
                        continue;
                    if (HasAttribute(field, "NonSerializedAttribute"))
                        continue;
                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");
                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else if (!isPublic && !hasSerializeField)
                    {
                        continue;
                    }
                    if (HasReferenceAttribute(field) ||
                        field.Type is not INamedTypeSymbol aggregateType ||
                        !IsSerializableAggregateType(field.Type) ||
                        !TryAnalyzeAggregateType(
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out _,
                            out _,
                            referenceBuilder))
                    {
                        continue;
                    }

                    AddAggregateFieldInfos(
                        aggregateFields,
                        seenPaths,
                        aggregateType,
                        new List<string> { field.Name },
                        referenceBuilder);
                }
            }
            return aggregateFields;
        }

        private static IEnumerable<INamedTypeSymbol> SerializableOwnerHierarchy(
            INamedTypeSymbol symbol,
            bool baseFirst)
        {
            var hierarchy = new List<INamedTypeSymbol>();
            INamedTypeSymbol? current = symbol;
            while (current != null && !IsExactEngineType(current, BehaviourName) &&
                   current.SpecialType != SpecialType.System_Object)
            {
                hierarchy.Add(current);
                current = current.BaseType;
            }
            if (baseFirst)
                hierarchy.Reverse();
            return hierarchy;
        }

        private static void AddAggregateFieldInfos(
            List<AggregateFieldInfo> aggregateFields,
            HashSet<string> seenPaths,
            INamedTypeSymbol aggregateType,
            List<string> memberPath,
            ReferenceModelBuilder? referenceBuilder)
        {
            string canonicalName = string.Join(".", memberPath);
            if (seenPaths.Add(canonicalName))
            {
                aggregateFields.Add(new AggregateFieldInfo(
                    canonicalName,
                    memberPath.ToArray(),
                    aggregateType.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty),
                    aggregateType.IsValueType));
            }

            foreach (IFieldSymbol field in GetSerializableAggregateFields(aggregateType))
            {
                if (HasReferenceAttribute(field) ||
                    field.Type is not INamedTypeSymbol nestedType ||
                    !IsSerializableAggregateType(field.Type))
                {
                    continue;
                }
                memberPath.Add(field.Name);
                AddAggregateFieldInfos(
                    aggregateFields,
                    seenPaths,
                    nestedType,
                    memberPath,
                    referenceBuilder);
                memberPath.RemoveAt(memberPath.Count - 1);
            }
        }

    }
}
