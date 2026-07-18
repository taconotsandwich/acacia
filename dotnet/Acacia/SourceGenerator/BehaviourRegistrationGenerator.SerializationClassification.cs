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
        private static SerializableFieldInfo? ClassifySerializableField(
            string fieldName,
            string codeTypeName,
            string fullTypeName,
            ITypeSymbol typeSymbol,
            int depth = 0,
            bool useAccessor = false,
            ReferenceContractInfo? referenceContract = null,
            ReferenceModelBuilder? referenceBuilder = null)
        {
            if (TryGetAssetRefType(typeSymbol, out string? assetTypeName, out string? assetTypeDisplayName))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "assetRef",
                    assetTypeName: assetTypeName,
                    assetTypeDisplayName: assetTypeDisplayName,
                    useAccessor: useAccessor);
            }

            // Primitives + string
            if (SerializablePrimitiveCategories.TryGetValue(fullTypeName, out string? primCategory))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, primCategory, useAccessor: useAccessor);
            }

            // Math types
            if (SerializableMathCategories.TryGetValue(fullTypeName, out string? mathCategory))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, mathCategory, useAccessor: useAccessor);
            }

            // Engine types
            if (SerializableEngineCategories.TryGetValue(fullTypeName, out string? engineCategory))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, engineCategory, useAccessor: useAccessor);
            }

            // Enum
            if (typeSymbol.TypeKind == TypeKind.Enum && typeSymbol is INamedTypeSymbol enumType)
            {
                var underlying = enumType.EnumUnderlyingType;
                string? underlyingName = underlying?.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                List<string> enumVariants = GetEnumVariantsForSymbol(enumType);
                return new SerializableFieldInfo(fieldName, codeTypeName, "enum",
                    enumUnderlyingType: underlyingName,
                    enumVariants: enumVariants,
                    useAccessor: useAccessor);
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
                string elemFull = arrayType.ElementType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string? refCat = referenceContract != null
                    ? "reference"
                    : ClassifyRefElementCategory(arrayType.ElementType);
                if (refCat != null || IsSerializableElementType(elemFull, arrayType.ElementType))
                {
                    string? elemCat = refCat ?? ClassifyElementType(elemFull, arrayType.ElementType);
                    string? elemComponentTypeDescriptorKey =
                        elemCat == "componentRef" && arrayType.ElementType is INamedTypeSymbol elemComponent
                            ? DescriptorKeyForComponentType(elemComponent)
                            : null;
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(arrayType.ElementType);
                    List<SerializableFieldInfo>? elemSub = refCat != null
                        ? null
                        : DiscoverElementSubFieldsIfSerializable(
                            arrayType.ElementType,
                            depth,
                            referenceBuilder);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "array",
                        elementTypeName: elemCode, elementCategory: elemCat,
                        elementComponentTypeDescriptorKey: elemComponentTypeDescriptorKey,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementEnumVariants: GetEnumVariantsForSymbol(arrayType.ElementType),
                        elementSubFields: elemSub,
                        useAccessor: useAccessor,
                        referenceContract: referenceContract);
                }
            }

            // List<T>
            if (typeSymbol is INamedTypeSymbol namedType1 &&
                namedType1.IsGenericType &&
                namedType1.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == "System.Collections.Generic.List<T>" &&
                namedType1.TypeArguments.Length == 1)
            {
                var elemType = namedType1.TypeArguments[0];
                string elemCode = elemType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elemFull = elemType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string? refCat = referenceContract != null
                    ? "reference"
                    : ClassifyRefElementCategory(elemType);
                if (refCat != null || IsSerializableElementType(elemFull, elemType))
                {
                    string? elemCat = refCat ?? ClassifyElementType(elemFull, elemType);
                    string? elemComponentTypeDescriptorKey =
                        elemCat == "componentRef" && elemType is INamedTypeSymbol elemComponent
                            ? DescriptorKeyForComponentType(elemComponent)
                            : null;
                    string? elemEnumUnderlying = GetEnumUnderlyingTypeForSymbol(elemType);
                    List<SerializableFieldInfo>? elemSub = refCat != null
                        ? null
                        : DiscoverElementSubFieldsIfSerializable(
                            elemType,
                            depth,
                            referenceBuilder);
                    return new SerializableFieldInfo(fieldName, codeTypeName, "list",
                        elementTypeName: elemCode, elementCategory: elemCat,
                        elementComponentTypeDescriptorKey: elemComponentTypeDescriptorKey,
                        elementEnumUnderlyingType: elemEnumUnderlying,
                        elementEnumVariants: GetEnumVariantsForSymbol(elemType),
                        elementSubFields: elemSub,
                        useAccessor: useAccessor,
                        referenceContract: referenceContract);
                }
            }

            // HashSet<T>. The native collection uses the platform's default scalar
            // equality (ordinal for strings), so only scalar/string/enum and UUID
            // reference elements are accepted.
            if (typeSymbol is INamedTypeSymbol hashSetType &&
                hashSetType.IsGenericType &&
                hashSetType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == "System.Collections.Generic.HashSet<T>" &&
                hashSetType.TypeArguments.Length == 1)
            {
                ITypeSymbol elementType = hashSetType.TypeArguments[0];
                string elementCode = elementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string elementFull = elementType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                string? referenceCategory = referenceContract != null
                    ? "reference"
                    : ClassifyRefElementCategory(elementType);
                string? elementCategory = referenceCategory ?? ClassifyElementType(elementFull, elementType);
                if (IsSupportedDynamicScalarCategory(elementCategory) ||
                    IsRefElementCategory(elementCategory) ||
                    IsSerializableStructType(elementType))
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
                            elementType,
                            depth,
                            referenceBuilder),
                        elementComponentTypeDescriptorKey: componentTypeDescriptorKey,
                        useAccessor: useAccessor,
                        referenceContract: referenceContract);
                }
            }

            // Dictionary<K,V>
            if (typeSymbol is INamedTypeSymbol namedType2 &&
                namedType2.IsGenericType &&
                namedType2.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == "System.Collections.Generic.Dictionary<TKey, TValue>" &&
                namedType2.TypeArguments.Length == 2)
            {
                var keyType = namedType2.TypeArguments[0];
                var valType = namedType2.TypeArguments[1];
                string keyCode = keyType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string valCode = valType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                string keyFull = keyType.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                string valFull = valType.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                string? keyCat = ClassifyElementType(keyFull, keyType);
                string? valueReferenceCategory = referenceContract != null
                    ? "reference"
                    : ClassifyRefElementCategory(valType);
                string? valCat = valueReferenceCategory ?? ClassifyElementType(valFull, valType);
                if ((IsSupportedDynamicScalarCategory(keyCat) || IsSerializableStructType(keyType)) &&
                    (IsSupportedDynamicScalarCategory(valCat) || IsRefElementCategory(valCat) ||
                        IsSerializableStructType(valType)))
                {
                    List<SerializableFieldInfo>? keySubFields =
                        DiscoverElementSubFieldsIfSerializable(
                            keyType,
                            depth,
                            referenceBuilder);
                    if (ContainsReferenceContract(keySubFields))
                        return null;
                    string? keyEnumUnderlying = GetEnumUnderlyingTypeForSymbol(keyType);
                    string? valEnumUnderlying = GetEnumUnderlyingTypeForSymbol(valType);
                    string? valueComponentTypeDescriptorKey =
                        valCat == "componentRef" && valType is INamedTypeSymbol valueComponentType
                            ? DescriptorKeyForComponentType(valueComponentType)
                            : null;
                    return new SerializableFieldInfo(fieldName, codeTypeName, "dictionary",
                        keyTypeName: keyCode, keyCategory: keyCat,
                        valueTypeName: valCode, valueCategory: valCat,
                        keyEnumUnderlyingType: keyEnumUnderlying,
                        valueEnumUnderlyingType: valEnumUnderlying,
                        keyEnumVariants: GetEnumVariantsForSymbol(keyType),
                        valueEnumVariants: GetEnumVariantsForSymbol(valType),
                        keySubFields: keySubFields,
                        valueSubFields: referenceContract != null
                            ? null
                            : DiscoverElementSubFieldsIfSerializable(
                                valType,
                                depth,
                                referenceBuilder),
                        valueComponentTypeDescriptorKey: valueComponentTypeDescriptorKey,
                        useAccessor: useAccessor,
                        referenceContract: referenceContract);
                }
            }

            if (referenceContract != null && IsDirectReferenceFieldType(typeSymbol))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "reference",
                    useAccessor: useAccessor,
                    referenceContract: referenceContract);
            }

            // World reference: a live Node. Serialized as the node's NodeId Guid and
            // eager-resolved through World.TryGetNode on read.
            if (IsNodeType(typeSymbol))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "nodeRef", useAccessor: useAccessor);
            }

            // World reference: a component on a node. Serialized as the OWNING node's
            // NodeId Guid and resolved via World.TryGetNode + node.TryGet<T> on read.
            if (typeSymbol is INamedTypeSymbol componentType && InheritsFrom(componentType, "Component"))
            {
                return new SerializableFieldInfo(
                    fieldName,
                    codeTypeName,
                    "componentRef",
                    componentTypeDescriptorKey: DescriptorKeyForComponentType(componentType),
                    useAccessor: useAccessor);
            }

            // AcaciaData subclass. Kept as a distinct category so the existing data-asset
            // handling (and its tests) is unchanged; serialized as the AssetId Guid.
            if (typeSymbol is INamedTypeSymbol namedType3 && InheritsFrom(namedType3, "AcaciaData"))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "data", useAccessor: useAccessor);
            }

            // Library reference: any other bare Asset subclass (NodeAsset, etc.).
            // Serialized as the AssetId Guid and resolved via Assets.TryGetLoaded on read.
            if (typeSymbol is INamedTypeSymbol assetType && InheritsFrom(assetType, "Asset"))
            {
                return new SerializableFieldInfo(fieldName, codeTypeName, "assetRefBare", useAccessor: useAccessor);
            }

            // [Serializable] class/struct
            if (depth < 16 &&
                (typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct) &&
                HasSerializableAttribute(typeSymbol))
            {
                List<SerializableFieldInfo>? subFields = null;
                if (typeSymbol is INamedTypeSymbol serNamedType)
                {
                    subFields = DiscoverSerializableSubFields(
                        serNamedType,
                        depth + 1,
                        referenceBuilder);
                }
                return new SerializableFieldInfo(fieldName, codeTypeName, "serializable",
                    subFields: subFields,
                    useAccessor: useAccessor);
            }

            // Not serializable
            return null;
        }

        private static List<SerializableFieldInfo>? DiscoverElementSubFieldsIfSerializable(
            ITypeSymbol typeSymbol,
            int depth,
            ReferenceModelBuilder? referenceBuilder = null)
        {
            if (depth >= 16) return null;
            if (typeSymbol is not INamedTypeSymbol namedType) return null;
            if (typeSymbol.TypeKind != TypeKind.Struct) return null;
            string? cat = ClassifyElementType(
                typeSymbol.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty),
                typeSymbol);
            if (cat != "serializable") return null;
            if (!TryAnalyzeAggregateType(
                namedType,
                collectionRole: true,
                namedType.Name,
                out _,
                out _,
                referenceBuilder))
            {
                return null;
            }
            return DiscoverSerializableSubFields(namedType, depth + 1, referenceBuilder);
        }

        private static List<SerializableFieldInfo> DiscoverSerializableSubFields(
            INamedTypeSymbol typeSymbol,
            int depth,
            ReferenceModelBuilder? referenceBuilder = null)
        {
            var result = new List<SerializableFieldInfo>();
            var seenNames = new HashSet<string>();
            INamedTypeSymbol? cur = typeSymbol;
            while (cur != null && cur.SpecialType != SpecialType.System_Object)
            {
                foreach (ISymbol member in cur.GetMembers())
                {
                    if (member is not IFieldSymbol field) continue;
                    if (field.IsStatic || field.IsConst || field.IsReadOnly) continue;
                    if (HasAttribute(field, "NonSerializedAttribute")) continue;
                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");
                    if (!isPublic && !hasSerializeField) continue;
                    if (!seenNames.Add(field.Name)) continue;

                    string nestedCodeType = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string nestedFullType = field.Type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                    ReferenceContractInfo? referenceContract =
                        referenceBuilder?.AnalyzeField(field);
                    if (HasReferenceAttribute(field) && referenceContract == null)
                        continue;
                    SerializableFieldInfo? nestedInfo = ClassifySerializableField(
                        field.Name,
                        nestedCodeType,
                        nestedFullType,
                        field.Type,
                        depth,
                        useAccessor: RequiresFieldAccessor(field),
                        referenceContract: referenceContract,
                        referenceBuilder: referenceBuilder);
                    if (nestedInfo != null)
                        result.Add(nestedInfo);
                }
                cur = cur.BaseType;
            }
            return result;
        }

        private static string? ClassifyElementType(string fullTypeName, ITypeSymbol typeSymbol)
        {
            if (SerializablePrimitiveCategories.TryGetValue(fullTypeName, out string? primCat))
                return primCat;
            if (SerializableMathCategories.TryGetValue(fullTypeName, out string? mathCat))
                return mathCat;
            if (SerializableEngineCategories.TryGetValue(fullTypeName, out string? engCat))
                return engCat;
            if (typeSymbol.TypeKind == TypeKind.Enum)
                return "enum";
            if (typeSymbol is INamedTypeSymbol nt && InheritsFrom(nt, "AcaciaData"))
                return "data";
            if ((typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct) &&
                HasSerializableAttribute(typeSymbol))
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
            if (typeSymbol is INamedTypeSymbol named && InheritsFrom(named, "Component"))
                return "componentRef";
            return null;
        }

        private static string DescriptorKeyForComponentType(INamedTypeSymbol componentType)
        {
            if (InheritsFrom(componentType, BehaviourName))
            {
                string fullName = componentType
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
                return ScriptDescriptorKey(fullName);
            }

            return DefaultDescriptorKeyForComponent(componentType.Name);
        }

        /// <summary>
        /// True for the collection element categories that store a 16-byte UUID per
        /// element (a woven reference element): <c>assetRef</c>, <c>nodeRef</c>,
        /// <c>componentRef</c>.
        /// </summary>
        private static bool IsRefElementCategory(string? category)
        {
            switch (category)
            {
                case "assetRef":
                case "nodeRef":
                case "componentRef":
                case "reference":
                    return true;
                default:
                    return false;
            }
        }

        private static string? GetEnumUnderlyingTypeForSymbol(ITypeSymbol typeSymbol)
        {
            if (typeSymbol.TypeKind == TypeKind.Enum && typeSymbol is INamedTypeSymbol enumType)
            {
                var underlying = enumType.EnumUnderlyingType;
                return underlying?.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty);
            }
            return null;
        }

        private static List<string> GetEnumVariantsForSymbol(ITypeSymbol typeSymbol)
        {
            if (typeSymbol.TypeKind != TypeKind.Enum || typeSymbol is not INamedTypeSymbol enumType)
                return new List<string>();

            return enumType
                .GetMembers()
                .OfType<IFieldSymbol>()
                .Where(member => member.HasConstantValue)
                .Select(member => member.Name)
                .ToList();
        }

        private static bool IsSerializableElementType(string fullTypeName, ITypeSymbol typeSymbol)
        {
            if (SerializablePrimitiveCategories.ContainsKey(fullTypeName)) return true;
            if (SerializableMathCategories.ContainsKey(fullTypeName)) return true;
            if (SerializableEngineCategories.ContainsKey(fullTypeName)) return true;
            if (typeSymbol.TypeKind == TypeKind.Enum) return true;
            if (typeSymbol is INamedTypeSymbol nt && InheritsFrom(nt, "AcaciaData")) return true;
            if ((typeSymbol.TypeKind == TypeKind.Class || typeSymbol.TypeKind == TypeKind.Struct) &&
                HasSerializableAttribute(typeSymbol)) return true;
            return false;
        }

        private static bool IsSerializableStructType(ITypeSymbol typeSymbol)
        {
            return typeSymbol.TypeKind == TypeKind.Struct && HasSerializableAttribute(typeSymbol);
        }

        private static bool HasSerializableAttribute(ITypeSymbol typeSymbol)
        {
            foreach (AttributeData attr in typeSymbol.GetAttributes())
            {
                if (IsExactSystemType(attr.AttributeClass, "SerializableAttribute"))
                    return true;
            }
            return false;
        }

        /// <summary>
        /// True when the type is the engine's <c>Acacia.Engine.Node</c> world-reference type.
        /// </summary>
        private static bool IsNodeType(ITypeSymbol typeSymbol)
        {
            return typeSymbol is INamedTypeSymbol named &&
                IsExactEngineType(named, "Node");
        }

        private static bool IsFixedNativeField(IFieldSymbol field)
        {
            if (TryGetAssetRefType(field.Type, out _, out _))
                return true;

            // Node/component world references occupy a fixed 16-byte UUID slot.
            if (IsNodeType(field.Type))
                return true;
            if (field.Type is INamedTypeSymbol componentType &&
                InheritsFrom(componentType, "Component"))
                return true;

            if (field.Type.TypeKind == TypeKind.Enum)
                return true;

            string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            return SupportedFixedNativeTypes.ContainsKey(fullTypeName);
        }

    }
}
