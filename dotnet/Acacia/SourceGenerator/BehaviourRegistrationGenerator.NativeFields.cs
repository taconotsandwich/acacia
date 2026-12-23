using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static List<FixedNativeFieldInfo> CollectFixedNativeFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            ReferenceModelBuilder? referenceBuilder = null,
            bool woven = false
        )
        {
            // A base's fields come first, so every type deriving from it keeps them at the
            // offsets and field IDs the base's woven accessors bake. A base in another assembly
            // precedes every type of this one, and its woven fields are properties.
            List<FixedNativeFieldInfo> fixedNativeFields = new List<FixedNativeFieldInfo>();
            foreach (WovenInheritedField inherited in OwnerWovenInheritedFields(symbol, compilation, baseFirst: true))
            {
                FixedNativeFieldInfo? wovenField = CreateFixedNativeFieldInfo(
                    inherited.Property.Type,
                    inherited.Property.Name,
                    new[] { inherited.Property.Name },
                    inherited.Default
                );
                if (wovenField != null)
                    fixedNativeFields.Add(wovenField);
            }
            IAssemblySymbol consumer = compilation.Assembly;
            foreach (IFieldSymbol field in OwnerSerializedFields(symbol, consumer, baseFirst: true, woven))
            {
                ReferenceContractInfo? referenceContract = referenceBuilder?.AnalyzeField(field);
                if (HasReferenceAttribute(field) && referenceContract == null)
                    continue;

                if (
                    referenceContract == null
                    && field.Type is INamedTypeSymbol aggregateType
                    && IsSerializableAggregateType(field.Type)
                )
                {
                    if (
                        TryAnalyzeAggregateType(
                            consumer,
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> aggregateLeaves,
                            out _,
                            referenceBuilder
                        )
                    )
                    {
                        IReadOnlyDictionary<string, FieldDefaultInfo> defaults = GetAggregateLeafDefaults(
                            field,
                            aggregateLeaves,
                            compilation
                        );
                        foreach (AggregateLeafInfo leaf in aggregateLeaves)
                        {
                            bool isDirectReferenceLeaf =
                                leaf.FieldInfo.ReferenceContract != null && IsDirectReferenceFieldType(leaf.Field.Type);
                            if (!IsFixedNativeField(leaf.Field) && !isDirectReferenceLeaf)
                                continue;
                            string[] memberPath = new[] { field.Name }.Concat(leaf.RelativePath).ToArray();
                            string canonicalName = string.Join(".", memberPath);
                            FieldDefaultInfo leafDefault = defaults[string.Join(".", leaf.RelativePath)];
                            FixedNativeFieldInfo? flattened = CreateFixedNativeFieldInfo(
                                leaf.Field.Type,
                                canonicalName,
                                memberPath,
                                leafDefault,
                                referenceContract: isDirectReferenceLeaf ? leaf.FieldInfo.ReferenceContract : null
                            );
                            if (flattened != null)
                            {
                                flattened.SetFormerNames(
                                    FormerPaths(new[] { field }.Concat(leaf.PathFields).ToArray())
                                );
                                fixedNativeFields.Add(flattened);
                            }
                        }
                    }
                    continue;
                }

                FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);

                ReferenceContractInfo? fixedReferenceContract =
                    referenceContract != null && IsDirectReferenceFieldType(field.Type) ? referenceContract : null;
                FixedNativeFieldInfo? directNative = CreateFixedNativeFieldInfo(
                    field.Type,
                    field.Name,
                    new[] { field.Name },
                    fieldDefault,
                    fixedReferenceContract
                );
                if (directNative != null)
                {
                    directNative.SetFormerNames(FormerPaths(new[] { field }));
                    fixedNativeFields.Add(directNative);
                    continue;
                }

                // Variable-size fields are handled by CollectDynamicFields; unsupported
                // fields are caught by the violation checker.
            }
            return fixedNativeFields;
        }

        private static FixedNativeFieldInfo? CreateFixedNativeFieldInfo(
            ITypeSymbol fieldType,
            string name,
            IReadOnlyList<string> memberPath,
            FieldDefaultInfo fieldDefault,
            ReferenceContractInfo? referenceContract = null
        )
        {
            string codeTypeName = fieldType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullTypeName = fieldType.ClrName();

            if (referenceContract != null && IsDirectReferenceFieldType(fieldType))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "reference",
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: "null",
                    memberPath: memberPath,
                    referenceContract: referenceContract,
                    referenceTypeName: codeTypeName
                );
            }

            if (TryGetAssetRefType(fieldType, out _, out _))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "assetRef",
                    assetRefTypeName: codeTypeName,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath
                );
            }

            if (IsNodeType(fieldType))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "nodeRef",
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath
                );
            }

            if (fieldType is INamedTypeSymbol componentType && GeneratorTypes.InheritsFrom(componentType, "Component"))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "componentRef",
                    refComponentTypeName: codeTypeName,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath
                );
            }

            if (
                fieldType.TypeKind == TypeKind.Enum
                && fieldType is INamedTypeSymbol enumType
                && enumType.EnumUnderlyingType != null
            )
            {
                string underlyingName = enumType.EnumUnderlyingType.ClrName();
                if (SupportedFixedNativeTypes.TryGetValue(underlyingName, out string? mappedName))
                {
                    return new FixedNativeFieldInfo(
                        name,
                        mappedName,
                        codeTypeName,
                        isEnum: true,
                        hasInitializer: fieldDefault.HasInitializer,
                        defaultValueJson: fieldDefault.DefaultValueJson,
                        memberPath: memberPath
                    );
                }
            }

            if (IsU32MaskType(fieldType))
            {
                return new FixedNativeFieldInfo(
                    name,
                    "uint",
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath
                );
            }

            if (SupportedFixedNativeTypes.TryGetValue(fullTypeName, out string? mapped))
            {
                return new FixedNativeFieldInfo(
                    name,
                    mapped,
                    hasInitializer: fieldDefault.HasInitializer,
                    defaultValueJson: fieldDefault.DefaultValueJson,
                    memberPath: memberPath
                );
            }

            return null;
        }

        private static List<SerializableFieldInfo> CollectDynamicFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            ReferenceModelBuilder? referenceBuilder = null,
            bool baseFirst = false,
            bool woven = false
        )
        {
            List<SerializableFieldInfo> dynamicFields = new List<SerializableFieldInfo>();
            IAssemblySymbol consumer = compilation.Assembly;
            foreach (IFieldSymbol field in OwnerSerializedFields(symbol, consumer, baseFirst, woven))
            {
                ReferenceContractInfo? referenceContract = referenceBuilder?.AnalyzeField(field);
                if (HasReferenceAttribute(field) && referenceContract == null)
                    continue;

                if (
                    referenceContract == null
                    && field.Type is INamedTypeSymbol aggregateType
                    && IsSerializableAggregateType(field.Type)
                )
                {
                    if (
                        TryAnalyzeAggregateType(
                            consumer,
                            aggregateType,
                            collectionRole: false,
                            field.Name,
                            out List<AggregateLeafInfo> aggregateLeaves,
                            out _,
                            referenceBuilder
                        )
                    )
                    {
                        IReadOnlyDictionary<string, FieldDefaultInfo> defaults = GetAggregateLeafDefaults(
                            field,
                            aggregateLeaves,
                            compilation
                        );
                        foreach (AggregateLeafInfo leaf in aggregateLeaves)
                        {
                            if (IsFixedNativeField(leaf.Field))
                                continue;
                            string[] memberPath = new[] { field.Name }.Concat(leaf.RelativePath).ToArray();
                            string canonicalName = string.Join(".", memberPath);
                            string leafCodeTypeName = leaf.Field.Type.ToDisplayString(
                                SymbolDisplayFormat.FullyQualifiedFormat
                            );
                            string leafFullTypeName = leaf.Field.Type.ClrName();
                            SerializableFieldInfo? flattened = ClassifySerializableField(
                                consumer,
                                canonicalName,
                                leafCodeTypeName,
                                leafFullTypeName,
                                leaf.Field.Type,
                                depth: 0,
                                referenceContract: leaf.FieldInfo.ReferenceContract,
                                referenceBuilder: referenceBuilder
                            );
                            if (flattened == null || !IsNativeBackedDynamicField(flattened))
                                continue;
                            FieldDefaultInfo leafDefault = defaults[string.Join(".", leaf.RelativePath)];
                            flattened.SetMemberPath(memberPath);
                            flattened.SetFormerNames(FormerPaths(new[] { field }.Concat(leaf.PathFields).ToArray()));
                            flattened.SetDefaultValue(
                                leafDefault.HasInitializer,
                                leafDefault.DefaultValueJson,
                                leafDefault.DescriptorDefaultValueJson
                            );
                            dynamicFields.Add(flattened);
                        }
                    }
                    continue;
                }

                if (IsFixedNativeField(field))
                    continue;

                string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string fullTypeName = field.Type.ClrName();

                SerializableFieldInfo? info = ClassifySerializableField(
                    consumer,
                    field.Name,
                    codeTypeName,
                    fullTypeName,
                    field.Type,
                    referenceContract: referenceContract,
                    referenceBuilder: referenceBuilder
                );
                if (info != null && IsNativeBackedDynamicField(info))
                {
                    FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);
                    info.SetDefaultValue(
                        fieldDefault.HasInitializer,
                        fieldDefault.DefaultValueJson,
                        fieldDefault.DescriptorDefaultValueJson
                    );
                    info.SetFormerNames(FormerPaths(new[] { field }));
                    dynamicFields.Add(info);
                }
            }
            return dynamicFields;
        }

        private static List<AggregateFieldInfo> CollectAggregateFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            ReferenceModelBuilder? referenceBuilder = null,
            bool baseFirst = false,
            bool woven = false
        )
        {
            var aggregateFields = new List<AggregateFieldInfo>();
            var seenPaths = new HashSet<string>(StringComparer.Ordinal);
            IAssemblySymbol consumer = compilation.Assembly;
            foreach (IFieldSymbol field in OwnerSerializedFields(symbol, consumer, baseFirst, woven))
            {
                if (
                    HasReferenceAttribute(field)
                    || field.Type is not INamedTypeSymbol aggregateType
                    || !IsSerializableAggregateType(field.Type)
                    || !TryAnalyzeAggregateType(
                        consumer,
                        aggregateType,
                        collectionRole: false,
                        field.Name,
                        out _,
                        out _,
                        referenceBuilder
                    )
                )
                {
                    continue;
                }

                AddAggregateFieldInfos(
                    consumer,
                    aggregateFields,
                    seenPaths,
                    aggregateType,
                    new List<string> { field.Name },
                    referenceBuilder
                );
            }
            return aggregateFields;
        }

        /// <summary>
        /// The serialized fields of a script or reference type under <see cref="GeneratorFields"/>,
        /// less a field whose name a more-derived non-serialized field takes: the weaver binds
        /// fields by name, so it would reach the hiding field; ACACIA017 reports it. Unless
        /// <paramref name="woven"/> is set, an inherited non-public field must also be protected,
        /// so the code generated into <paramref name="symbol"/> can name it. With
        /// <paramref name="woven"/> the weaver turns each field into a blob-backed property of its
        /// declaring type, and nothing generated names the field, so an inherited private field
        /// keeps its slot in the layout of every type deriving from it.
        /// </summary>
        private static List<IFieldSymbol> OwnerSerializedFields(
            INamedTypeSymbol symbol,
            IAssemblySymbol consumer,
            bool baseFirst = false,
            bool woven = false
        )
        {
            List<IFieldSymbol> fields = GeneratorFields.Collect(symbol, consumer, IsOwnerHierarchyRoot, baseFirst);
            fields.RemoveAll(field =>
                (!woven && !IsReachableFromOwner(symbol, field))
                || GeneratorFields.FindHidingField(symbol, field) != null
            );
            return fields;
        }

        /// <summary>True when code on <paramref name="symbol"/> can name <paramref name="field"/>.</summary>
        private static bool IsReachableFromOwner(INamedTypeSymbol symbol, IFieldSymbol field) =>
            SymbolEqualityComparer.Default.Equals(field.ContainingType, symbol)
            || field.DeclaredAccessibility == Accessibility.Public
            || IsInheritedFieldAccessible(field);

        /// <summary>The first base type whose fields a script or reference type does not serialize.</summary>
        private static bool IsOwnerHierarchyRoot(INamedTypeSymbol type) =>
            GeneratorTypes.IsExactEngineType(type, BehaviourName) || type.SpecialType == SpecialType.System_Object;

        private static IEnumerable<INamedTypeSymbol> SerializableOwnerHierarchy(INamedTypeSymbol symbol)
        {
            for (
                INamedTypeSymbol? current = symbol;
                current != null && !IsOwnerHierarchyRoot(current);
                current = current.BaseType
            )
                yield return current;
        }

        private static void AddAggregateFieldInfos(
            IAssemblySymbol consumer,
            List<AggregateFieldInfo> aggregateFields,
            HashSet<string> seenPaths,
            INamedTypeSymbol aggregateType,
            List<string> memberPath,
            ReferenceModelBuilder? referenceBuilder
        )
        {
            string canonicalName = string.Join(".", memberPath);
            if (seenPaths.Add(canonicalName))
            {
                aggregateFields.Add(
                    new AggregateFieldInfo(
                        canonicalName,
                        memberPath.ToArray(),
                        aggregateType.ClrName(),
                        aggregateType.IsValueType
                    )
                );
            }

            foreach (IFieldSymbol field in GetSerializableAggregateFields(consumer, aggregateType))
            {
                if (
                    HasReferenceAttribute(field)
                    || field.Type is not INamedTypeSymbol nestedType
                    || !IsSerializableAggregateType(field.Type)
                )
                {
                    continue;
                }
                memberPath.Add(field.Name);
                AddAggregateFieldInfos(consumer, aggregateFields, seenPaths, nestedType, memberPath, referenceBuilder);
                memberPath.RemoveAt(memberPath.Count - 1);
            }
        }
    }
}
