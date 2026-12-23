using System.Collections.Generic;
using Acacia.Shared;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static SerializableFieldInfo? ClassifySerializableField(
            IAssemblySymbol consumer,
            string fieldName,
            string codeTypeName,
            string fullTypeName,
            ITypeSymbol typeSymbol,
            int depth = 0,
            ReferenceContractInfo? referenceContract = null,
            ReferenceModelBuilder? referenceBuilder = null
        )
        {
            if (TryGetAssetRefType(typeSymbol, out string? assetTypeName, out string? assetTypeDisplayName))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "assetRef",
                    assetTypeName: assetTypeName,
                    assetTypeDisplayName: assetTypeDisplayName
                );
            }

            // Primitives, string, math and engine value types
            if (SerializableFieldCategories.TryGetValue(fullTypeName, out string? category))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, category);
            }

            // An engine mask is stored and described as its uint.
            if (IsU32MaskType(typeSymbol))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "uint");
            }

            // Enum
            if (typeSymbol.TypeKind == TypeKind.Enum && typeSymbol is INamedTypeSymbol enumType)
            {
                var underlying = enumType.EnumUnderlyingType;
                string? underlyingName = underlying?.ClrName();
                List<EnumMemberInfo> enumVariants = GetEnumVariantsForSymbol(enumType);
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "enum",
                    enumUnderlyingType: underlyingName,
                    enumVariants: enumVariants
                );
            }

            // Array (1D only). Element types may be scalars/strings, [Serializable]
            // aggregates, or the three world/asset reference kinds (AssetRef<T>,
            // Node, Component) — each stored as a 16-byte UUID element like a fixed
            // ref field. The ref categories are gated here (not through the shared
            // IsSerializableElementType, which also gates dictionary key/value types
            // where refs remain unsupported).
            if (typeSymbol is IArrayTypeSymbol arrayType && arrayType.Rank == 1)
            {
                string elemCode = arrayType.ElementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elemFull = arrayType.ElementType.ClrName();
                string? refCat =
                    referenceContract != null ? "reference" : ClassifyRefElementCategory(arrayType.ElementType);
                if (refCat != null || IsSerializableElementType(elemFull, arrayType.ElementType))
                {
                    string? elemCat = refCat ?? ClassifyElementType(elemFull, arrayType.ElementType);
                    string? elemComponentTypeDescriptorKey =
                        elemCat == "componentRef" && arrayType.ElementType is INamedTypeSymbol elemComponent
                            ? DescriptorKeyForComponentType(elemComponent)
                            : null;
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(arrayType.ElementType);
                    List<SerializableFieldInfo>? elemSub =
                        refCat != null
                            ? null
                            : DiscoverElementSubFieldsIfSerializable(
                                consumer,
                                arrayType.ElementType,
                                depth,
                                referenceBuilder
                            );
                    return new SerializableFieldInfo(
                        fieldName,
                        codeTypeName,
                        "array",
                        elementTypeName: elemCode,
                        elementCategory: elemCat,
                        elementComponentTypeDescriptorKey: elemComponentTypeDescriptorKey,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementEnumVariants: GetEnumVariantsForSymbol(arrayType.ElementType),
                        elementSubFields: elemSub,
                        referenceContract: referenceContract
                    );
                }
            }

            // List<T>
            if (GeneratorTypes.IsListType(typeSymbol, out ITypeSymbol? listElement))
            {
                var elemType = listElement!;
                string elemCode = elemType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elemFull = elemType.ClrName();
                string? refCat = referenceContract != null ? "reference" : ClassifyRefElementCategory(elemType);
                if (refCat != null || IsSerializableElementType(elemFull, elemType))
                {
                    string? elemCat = refCat ?? ClassifyElementType(elemFull, elemType);
                    string? elemComponentTypeDescriptorKey =
                        elemCat == "componentRef" && elemType is INamedTypeSymbol elemComponent
                            ? DescriptorKeyForComponentType(elemComponent)
                            : null;
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(elemType);
                    List<SerializableFieldInfo>? elemSub =
                        refCat != null
                            ? null
                            : DiscoverElementSubFieldsIfSerializable(consumer, elemType, depth, referenceBuilder);
                    return new SerializableFieldInfo(
                        fieldName,
                        codeTypeName,
                        "list",
                        elementTypeName: elemCode,
                        elementCategory: elemCat,
                        elementComponentTypeDescriptorKey: elemComponentTypeDescriptorKey,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementEnumVariants: GetEnumVariantsForSymbol(elemType),
                        elementSubFields: elemSub,
                        referenceContract: referenceContract
                    );
                }
            }

            // HashSet<T>. The native collection uses the platform's default scalar
            // equality (ordinal for strings), so only scalar/string/enum and UUID
            // reference elements are accepted.
            if (GeneratorTypes.IsHashSetType(typeSymbol, out ITypeSymbol? setElement))
            {
                ITypeSymbol elementType = setElement!;
                string elementCode = elementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elementFull = elementType.ClrName();
                string? referenceCategory =
                    referenceContract != null ? "reference" : ClassifyRefElementCategory(elementType);
                string? elementCategory = referenceCategory ?? ClassifyElementType(elementFull, elementType);
                if (
                    IsSupportedDynamicScalarCategory(elementCategory)
                    || IsRefElementCategory(elementCategory)
                    || IsSerializableStructType(elementType)
                )
                {
                    string? componentTypeDescriptorKey =
                        elementCategory == "componentRef" && elementType is INamedTypeSymbol hashSetComponentType
                            ? DescriptorKeyForComponentType(hashSetComponentType)
                            : null;
                    return new SerializableFieldInfo(
                        fieldName,
                        codeTypeName,
                        "hashSet",
                        elementTypeName: elementCode,
                        elementCategory: elementCategory,
                        elementEnumUnderlyingType: GetEnumUnderlyingTypeForSymbol(elementType),
                        elementEnumVariants: GetEnumVariantsForSymbol(elementType),
                        elementSubFields: DiscoverElementSubFieldsIfSerializable(
                            consumer,
                            elementType,
                            depth,
                            referenceBuilder
                        ),
                        elementComponentTypeDescriptorKey: componentTypeDescriptorKey,
                        referenceContract: referenceContract
                    );
                }
            }

            // Dictionary<K,V>
            if (
                GeneratorTypes.IsDictionaryType(
                    typeSymbol,
                    out ITypeSymbol? dictionaryKey,
                    out ITypeSymbol? dictionaryValue
                )
            )
            {
                var keyType = dictionaryKey!;
                var valType = dictionaryValue!;
                string keyCode = keyType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string valCode = valType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string keyFull = keyType.ClrName();
                string valFull = valType.ClrName();
                string? keyCat = ClassifyElementType(keyFull, keyType);
                string? valueReferenceCategory =
                    referenceContract != null ? "reference" : ClassifyRefElementCategory(valType);
                string? valCat = valueReferenceCategory ?? ClassifyElementType(valFull, valType);
                if (
                    (IsSupportedDynamicScalarCategory(keyCat) || IsSerializableStructType(keyType))
                    && (
                        IsSupportedDynamicScalarCategory(valCat)
                        || IsRefElementCategory(valCat)
                        || IsSerializableStructType(valType)
                    )
                )
                {
                    List<SerializableFieldInfo>? keySubFields = DiscoverElementSubFieldsIfSerializable(
                        consumer,
                        keyType,
                        depth,
                        referenceBuilder
                    );
                    if (ContainsReferenceContract(keySubFields))
                        return null;
                    string? keyEnumUnderlying = GetEnumUnderlyingTypeForSymbol(keyType);
                    string? valEnumUnderlying = GetEnumUnderlyingTypeForSymbol(valType);
                    string? valueComponentTypeDescriptorKey =
                        valCat == "componentRef" && valType is INamedTypeSymbol valueComponentType
                            ? DescriptorKeyForComponentType(valueComponentType)
                            : null;
                    return new SerializableFieldInfo(
                        fieldName,
                        codeTypeName,
                        "dictionary",
                        keyTypeName: keyCode,
                        keyCategory: keyCat,
                        valueTypeName: valCode,
                        valueCategory: valCat,
                        keyEnumUnderlyingType: keyEnumUnderlying,
                        valueEnumUnderlyingType: valEnumUnderlying,
                        keyEnumVariants: GetEnumVariantsForSymbol(keyType),
                        valueEnumVariants: GetEnumVariantsForSymbol(valType),
                        keySubFields: keySubFields,
                        valueSubFields: referenceContract != null
                            ? null
                            : DiscoverElementSubFieldsIfSerializable(consumer, valType, depth, referenceBuilder),
                        valueComponentTypeDescriptorKey: valueComponentTypeDescriptorKey,
                        referenceContract: referenceContract
                    );
                }
            }

            if (referenceContract != null && IsDirectReferenceFieldType(typeSymbol))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "reference",
                    referenceContract: referenceContract
                );
            }

            // World reference: a live Node. Serialized as the node's NodeId Guid and
            // eager-resolved through World.TryGetNode on read.
            if (IsNodeType(typeSymbol))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "nodeRef");
            }

            // World reference: a component on a node. Serialized as the OWNING node's
            // NodeId Guid and resolved via World.TryGetNode + node.TryGet<T> on read.
            if (typeSymbol is INamedTypeSymbol componentType && GeneratorTypes.InheritsFrom(componentType, "Component"))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "componentRef",
                    componentTypeDescriptorKey: DescriptorKeyForComponentType(componentType)
                );
            }

            // AcaciaDataAsset subclass. Kept as a distinct category so the existing data-asset
            // handling (and its tests) is unchanged; serialized as the AssetId Guid.
            if (typeSymbol is INamedTypeSymbol namedType3 && GeneratorTypes.InheritsFrom(namedType3, "AcaciaDataAsset"))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "data");
            }

            // Library reference: any other bare Asset subclass (NodeAsset, etc.).
            // Serialized as the AssetId Guid and resolved via Assets.TryGetLoaded on read.
            if (typeSymbol is INamedTypeSymbol assetType && GeneratorTypes.InheritsFrom(assetType, "Asset"))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "assetRefBare");
            }

            // [Serializable] class/struct
            if (
                depth < 16
                && (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct)
                && GeneratorTypes.HasSerializableAttribute(typeSymbol)
            )
            {
                List<SerializableFieldInfo>? subFields = null;
                if (typeSymbol is INamedTypeSymbol serNamedType)
                {
                    subFields = DiscoverSerializableSubFields(consumer, serNamedType, depth + 1, referenceBuilder);
                }
                return new SerializableFieldInfo(fieldName, codeTypeName, "serializable", subFields: subFields);
            }

            // Not serializable
            return null;
        }

        private static List<SerializableFieldInfo>? DiscoverElementSubFieldsIfSerializable(
            IAssemblySymbol consumer,
            ITypeSymbol typeSymbol,
            int depth,
            ReferenceModelBuilder? referenceBuilder = null
        )
        {
            if (depth >= 16)
                return null;
            if (typeSymbol is not INamedTypeSymbol namedType)
                return null;
            if (typeSymbol.TypeKind != TypeKind.Struct)
                return null;
            string? cat = ClassifyElementType(typeSymbol.ClrName(), typeSymbol);
            if (cat != "serializable")
                return null;
            if (
                !TryAnalyzeAggregateType(
                    consumer,
                    namedType,
                    collectionRole: true,
                    namedType.Name,
                    out _,
                    out _,
                    referenceBuilder
                )
            )
            {
                return null;
            }
            return DiscoverSerializableSubFields(consumer, namedType, depth + 1, referenceBuilder);
        }

        private static List<SerializableFieldInfo> DiscoverSerializableSubFields(
            IAssemblySymbol consumer,
            INamedTypeSymbol typeSymbol,
            int depth,
            ReferenceModelBuilder? referenceBuilder = null
        )
        {
            var result = new List<SerializableFieldInfo>();
            foreach (IFieldSymbol field in GeneratorFields.Collect(typeSymbol, consumer))
            {
                string nestedCodeType = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string nestedFullType = field.Type.ClrName();
                ReferenceContractInfo? referenceContract = referenceBuilder?.AnalyzeField(field);
                if (HasReferenceAttribute(field) && referenceContract == null)
                    continue;
                SerializableFieldInfo? nestedInfo = ClassifySerializableField(
                    consumer,
                    field.Name,
                    nestedCodeType,
                    nestedFullType,
                    field.Type,
                    depth,
                    referenceContract: referenceContract,
                    referenceBuilder: referenceBuilder
                );
                if (nestedInfo != null)
                {
                    nestedInfo.SetFormerNames(GeneratorTypes.FormerNames(field));
                    result.Add(nestedInfo);
                }
            }
            return result;
        }

        private static string? ClassifyElementType(string fullTypeName, ITypeSymbol typeSymbol)
        {
            if (SerializableFieldCategories.TryGetValue(fullTypeName, out string? category))
                return category;
            if (IsU32MaskType(typeSymbol))
                return "uint";
            if (typeSymbol.TypeKind == TypeKind.Enum)
                return "enum";
            if (typeSymbol is INamedTypeSymbol nt && GeneratorTypes.InheritsFrom(nt, "AcaciaDataAsset"))
                return "data";
            if (
                (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct)
                && GeneratorTypes.HasSerializableAttribute(typeSymbol)
            )
                return "serializable";
            return null;
        }

        /// <summary>
        /// Classify a collection element type as one of the three world/asset
        /// reference kinds, or <c>null</c> when it is not a reference. Mirrors the
        /// fixed-field ref classification: <c>AssetRef&lt;T&gt;</c> → <c>assetRef</c>
        /// (element tag 17), the engine <c>Node</c> → <c>nodeRef</c>, and any
        /// <c>Component</c> subclass → <c>componentRef</c> (both element tag 18). The
        /// weaver re-derives node-vs-component from Cecil, so both map to tag 18 here.
        /// </summary>
        private static string? ClassifyRefElementCategory(ITypeSymbol typeSymbol)
        {
            if (TryGetAssetRefType(typeSymbol, out _, out _))
                return "assetRef";
            if (IsNodeType(typeSymbol))
                return "nodeRef";
            if (typeSymbol is INamedTypeSymbol named && GeneratorTypes.InheritsFrom(named, "Component"))
                return "componentRef";
            return null;
        }

        private static string DescriptorKeyForComponentType(INamedTypeSymbol componentType)
        {
            if (GeneratorTypes.InheritsFrom(componentType, BehaviourName))
            {
                return ScriptDescriptorKey(componentType.CanonicalName());
            }

            return ComponentDescriptorKeys.DescriptorKeyForComponent(
                componentType.Name,
                componentType.ContainingAssembly?.Name == "Acacia.Engine"
            );
        }

        /// <summary>
        /// True for the collection element categories that store a 16-byte UUID per
        /// element (a woven reference element): <c>assetRef</c>, <c>nodeRef</c>,
        /// <c>componentRef</c>.
        /// </summary>
        private static bool IsRefElementCategory(string? category) =>
            category switch
            {
                "assetRef" or "nodeRef" or "componentRef" or "reference" => true,
                _ => false,
            };

        private static string? GetEnumUnderlyingTypeForSymbol(ITypeSymbol typeSymbol)
        {
            if (typeSymbol.TypeKind == TypeKind.Enum && typeSymbol is INamedTypeSymbol enumType)
            {
                var underlying = enumType.EnumUnderlyingType;
                return underlying?.ClrName();
            }
            return null;
        }

        private static List<EnumMemberInfo> GetEnumVariantsForSymbol(ITypeSymbol typeSymbol)
        {
            List<EnumMemberInfo> members = new List<EnumMemberInfo>();
            if (typeSymbol.TypeKind != TypeKind.Enum || typeSymbol is not INamedTypeSymbol enumType)
                return members;

            foreach (IFieldSymbol member in enumType.GetMembers().OfType<IFieldSymbol>())
            {
                if (
                    member.HasConstantValue
                    && TrySerializeDescriptorConstant(member.ConstantValue, enumType, out string valueJson)
                )
                {
                    members.Add(new EnumMemberInfo(member.Name, valueJson));
                }
            }
            return members;
        }

        private static bool IsSerializableElementType(string fullTypeName, ITypeSymbol typeSymbol)
        {
            if (SerializableFieldCategories.ContainsKey(fullTypeName))
                return true;
            if (IsU32MaskType(typeSymbol))
                return true;
            if (typeSymbol.TypeKind == TypeKind.Enum)
                return true;
            if (typeSymbol is INamedTypeSymbol nt && GeneratorTypes.InheritsFrom(nt, "AcaciaDataAsset"))
                return true;
            if (
                (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct)
                && GeneratorTypes.HasSerializableAttribute(typeSymbol)
            )
                return true;
            return false;
        }

        private static bool IsSerializableStructType(ITypeSymbol typeSymbol)
        {
            return typeSymbol.TypeKind == TypeKind.Struct && GeneratorTypes.HasSerializableAttribute(typeSymbol);
        }

        /// <summary>
        /// True when the type is the engine's <c>Acacia.Engine.Node</c> world-reference type.
        /// </summary>
        private static bool IsNodeType(ITypeSymbol typeSymbol)
        {
            return typeSymbol is INamedTypeSymbol named && GeneratorTypes.IsExactEngineType(named, "Node");
        }

        /// <summary>
        /// True when the type is an engine mask that a field stores as its <c>uint</c>
        /// (<see cref="ScriptFieldTagContract.IsU32MaskTypeName"/>): the same slot, tag,
        /// descriptor and defaults as a <c>uint</c> field.
        /// </summary>
        private static bool IsU32MaskType(ITypeSymbol typeSymbol) =>
            typeSymbol is INamedTypeSymbol { TypeKind: TypeKind.Struct } named
            && named.ContainingAssembly?.Name == "Acacia.Engine"
            && ScriptFieldTagContract.IsU32MaskTypeName(named.ClrName());

        private static bool IsFixedNativeField(IFieldSymbol field)
        {
            if (TryGetAssetRefType(field.Type, out _, out _))
                return true;

            // Node/component world references occupy a fixed 16-byte UUID slot.
            if (IsNodeType(field.Type))
                return true;
            if (field.Type is INamedTypeSymbol componentType && GeneratorTypes.InheritsFrom(componentType, "Component"))
                return true;

            if (field.Type.TypeKind == TypeKind.Enum || IsU32MaskType(field.Type))
                return true;

            string fullTypeName = field.Type.ClrName();
            return SupportedFixedNativeTypes.ContainsKey(fullTypeName);
        }
    }
}
