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
        private static bool TrySerializeHashSetCreation(
            IObjectCreationOperation creation,
            ITypeSymbol elementType,
            bool descriptorValues,
            out string json)
        {
            var elements = new List<IOperation>();
            if (creation.Initializer != null)
            {
                if (!HasDefaultCollectionConstructor(creation))
                {
                    json = string.Empty;
                    return false;
                }

                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    if (initializer is not IInvocationOperation addCall ||
                        addCall.Arguments.Length != 1)
                    {
                        json = string.Empty;
                        return false;
                    }
                    elements.Add(addCall.Arguments[0].Value);
                }
            }
            else if (creation.Arguments.Length == 0 ||
                HasDefaultCollectionConstructor(creation))
            {
            }
            else if (creation.Arguments.Length == 1)
            {
                IOperation source = UnwrapDefaultOperation(creation.Arguments[0].Value);
                if (source is not IArrayCreationOperation arrayCreation ||
                    arrayCreation.Initializer == null)
                {
                    json = string.Empty;
                    return false;
                }
                elements.AddRange(arrayCreation.Initializer.ElementValues);
            }
            else
            {
                json = string.Empty;
                return false;
            }

            return TrySerializeHashSetElements(
                elements,
                elementType,
                descriptorValues,
                out json);
        }

        private static bool TrySerializeHashSetElements(
            IEnumerable<IOperation> elements,
            ITypeSymbol elementType,
            bool descriptorValues,
            out string json)
        {
            var values = new List<string>();
            var seenValues = new HashSet<string>(StringComparer.Ordinal);
            foreach (IOperation element in elements)
            {
                if (!TrySerializeCollectionElement(
                    element,
                    elementType,
                    descriptorValues,
                    out string valueJson))
                {
                    json = string.Empty;
                    return false;
                }
                string canonicalValue = CanonicalHashCollectionValue(
                    element,
                    elementType,
                    valueJson);
                if (!seenValues.Add(canonicalValue))
                    continue;
                values.Add(valueJson);
            }
            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TrySerializeCollectionElement(
            IOperation operation,
            ITypeSymbol type,
            bool descriptorValue,
            out string json)
        {
            return descriptorValue
                ? TrySerializeDescriptorDefaultOperation(operation, type, out json)
                : TrySerializeDefaultOperation(operation, type, out json);
        }

        private static bool HasDefaultCollectionConstructor(IObjectCreationOperation creation)
        {
            return creation.Arguments.Length == 0 ||
                (creation.Arguments.Length == 1 &&
                    (IsCapacityArgument(creation.Arguments[0]) ||
                        IsDefaultComparerArgument(creation.Arguments[0]))) ||
                (creation.Arguments.Length == 2 &&
                    IsCapacityArgument(creation.Arguments[0]) &&
                    IsDefaultComparerArgument(creation.Arguments[1]));
        }

        private static bool IsCapacityArgument(IArgumentOperation argument)
        {
            if (argument.Parameter?.Type.SpecialType != SpecialType.System_Int32)
                return false;

            IOperation operation = UnwrapDefaultOperation(argument.Value);
            return operation.ConstantValue.HasValue &&
                operation.ConstantValue.Value is int capacity &&
                capacity >= 0;
        }

        private static string CanonicalHashCollectionValue(
            IOperation operation,
            ITypeSymbol keyType,
            string serializedKey)
        {
            operation = UnwrapDefaultOperation(operation);
            string fullTypeName = keyType.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (fullTypeName == "System.Numerics.Vector2" ||
                fullTypeName == "System.Numerics.Vector3" ||
                fullTypeName == "System.Numerics.Vector4" ||
                fullTypeName == "System.Numerics.Quaternion")
            {
                return CanonicalizeFloatingVectorJson(serializedKey);
            }

            if (!operation.ConstantValue.HasValue || operation.ConstantValue.Value == null)
                return serializedKey;

            if (keyType.SpecialType == SpecialType.System_Single)
            {
                float value = Convert.ToSingle(
                    operation.ConstantValue.Value,
                    CultureInfo.InvariantCulture);
                return value == 0.0f ? "0.0" : serializedKey;
            }
            if (keyType.SpecialType == SpecialType.System_Double)
            {
                double value = Convert.ToDouble(
                    operation.ConstantValue.Value,
                    CultureInfo.InvariantCulture);
                return value == 0.0 ? "0.0" : serializedKey;
            }
            return serializedKey;
        }

        private static string CanonicalizeFloatingVectorJson(string serializedValue)
        {
            if (serializedValue.Length < 2 ||
                serializedValue[0] != '[' ||
                serializedValue[serializedValue.Length - 1] != ']')
            {
                return serializedValue;
            }

            string[] components = serializedValue
                .Substring(1, serializedValue.Length - 2)
                .Split(',');
            for (int i = 0; i < components.Length; i++)
            {
                if (float.TryParse(
                    components[i],
                    NumberStyles.Float,
                    CultureInfo.InvariantCulture,
                    out float value) &&
                    value == 0.0f)
                {
                    components[i] = "0.0";
                }
            }
            return "[" + string.Join(",", components) + "]";
        }

        private static bool IsDefaultComparerArgument(IArgumentOperation argument)
        {
            if (argument.Parameter?.Type is not INamedTypeSymbol parameterType ||
                !parameterType.IsGenericType ||
                parameterType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) !=
                    "System.Collections.Generic.IEqualityComparer<T>")
            {
                return false;
            }

            IOperation operation = UnwrapDefaultOperation(argument.Value);
            if (operation is IDefaultValueOperation ||
                (operation.ConstantValue.HasValue && operation.ConstantValue.Value == null))
            {
                return true;
            }
            if (operation is not IPropertyReferenceOperation property || !property.Property.IsStatic)
                return false;

            string containingType = property.Property.ContainingType
                .ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (property.Property.Name == "Ordinal" &&
                containingType == "System.StringComparer")
            {
                return true;
            }

            string constructedFrom = property.Property.ContainingType.IsGenericType
                ? property.Property.ContainingType.ConstructedFrom
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty)
                : string.Empty;
            return property.Property.Name == "Default" &&
                constructedFrom == "System.Collections.Generic.EqualityComparer<T>";
        }

        private static bool IsListType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            elementType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1)
            {
                return false;
            }

            string constructedFrom = namedType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (constructedFrom != "System.Collections.Generic.List<T>")
                return false;

            elementType = namedType.TypeArguments[0];
            return true;
        }

        private static bool IsDictionaryType(
            ITypeSymbol type,
            out ITypeSymbol? keyType,
            out ITypeSymbol? valueType)
        {
            keyType = null;
            valueType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 2 ||
                namedType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) !=
                    "System.Collections.Generic.Dictionary<TKey, TValue>")
            {
                return false;
            }

            keyType = namedType.TypeArguments[0];
            valueType = namedType.TypeArguments[1];
            return true;
        }

        private static bool IsHashSetType(ITypeSymbol type, out ITypeSymbol? elementType)
        {
            elementType = null;
            if (type is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1 ||
                namedType.ConstructedFrom.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) !=
                    "System.Collections.Generic.HashSet<T>")
            {
                return false;
            }

            elementType = namedType.TypeArguments[0];
            return true;
        }

        private static bool TryGetAssetRefType(
            ITypeSymbol typeSymbol,
            out string assetTypeName,
            out string assetTypeDisplayName)
        {
            assetTypeName = string.Empty;
            assetTypeDisplayName = string.Empty;

            if (typeSymbol is not INamedTypeSymbol namedType ||
                !namedType.IsGenericType ||
                namedType.TypeArguments.Length != 1)
            {
                return false;
            }

            if (!IsExactEngineType(namedType.ConstructedFrom, "AssetRef"))
                return false;

            if (namedType.TypeArguments[0] is not INamedTypeSymbol assetType ||
                !InheritsFrom(assetType, "Asset"))
            {
                return false;
            }

            assetTypeName = assetType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            assetTypeDisplayName = AssetReferenceKey(assetType);
            return true;
        }

        private static string AssetReferenceKey(INamedTypeSymbol assetType)
        {
            foreach (AttributeData attr in assetType.GetAttributes())
            {
                if (!IsExactEngineType(attr.AttributeClass, "AssetCatalogTypeAttribute"))
                {
                    continue;
                }
                if (attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is string key)
                {
                    return key;
                }
            }

            return assetType.Name;
        }

        private static bool IsNativeBackedDynamicField(SerializableFieldInfo field)
        {
            if (field.Category == "string")
                return true;

            if ((field.Category == "array" || field.Category == "list") &&
                (IsSupportedDynamicScalarCategory(field.ElementCategory) ||
                    IsRefElementCategory(field.ElementCategory) ||
                    (field.ElementCategory == "serializable" && field.ElementSubFields != null)))
                return true;

            if (field.Category == "dictionary" &&
                (IsSupportedDynamicScalarCategory(field.KeyCategory) ||
                    (field.KeyCategory == "serializable" && field.KeySubFields != null)) &&
                (IsSupportedDynamicScalarCategory(field.ValueCategory) ||
                    IsRefElementCategory(field.ValueCategory) ||
                    (field.ValueCategory == "serializable" && field.ValueSubFields != null)))
                return true;

            if (field.Category == "hashSet" &&
                (IsSupportedDynamicScalarCategory(field.ElementCategory) ||
                    IsRefElementCategory(field.ElementCategory) ||
                    (field.ElementCategory == "serializable" && field.ElementSubFields != null)))
                return true;

            return false;
        }

        private static bool ContainsReferenceContract(
            IReadOnlyList<SerializableFieldInfo>? fields)
        {
            if (fields == null)
                return false;
            return fields.Any(field =>
                field.ReferenceContract != null ||
                ContainsReferenceContract(field.SubFields));
        }

        private static bool IsSerializerSupportedField(SerializableFieldInfo field)
        {
            if (IsSerializerReferenceCategory(field.Category))
                return true;

            return IsNativeBackedDynamicField(field);
        }

        private static bool IsSerializerReferenceCategory(string? category)
        {
            switch (category)
            {
                case "nodeRef":
                case "componentRef":
                case "assetRefBare":
                    return true;
                default:
                    return false;
            }
        }

        private static bool IsSupportedDynamicScalarCategory(string? category)
        {
            switch (category)
            {
                case "int":
                case "float":
                case "double":
                case "bool":
                case "long":
                case "byte":
                case "sbyte":
                case "char":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                case "string":
                case "enum":
                case "Vector2":
                case "Vector3":
                case "Vector4":
                case "Quaternion":
                    return true;
                default:
                    return false;
            }
        }

        private readonly struct EcsFixedFieldManifest
        {
            public string RustType { get; }
            public int Size { get; }
            public int Align { get; }
            public byte TypeTag { get; }

            public EcsFixedFieldManifest(string rustType, int size, int align, byte typeTag)
            {
                RustType = rustType;
                Size = size;
                Align = align;
                TypeTag = typeTag;
            }
        }

        private readonly struct EcsDynamicFieldManifest
        {
            public byte Kind { get; }
            public byte ElementTag { get; }
            public byte KeyTag { get; }
            public byte ValueTag { get; }

            public EcsDynamicFieldManifest(byte kind, byte elementTag, byte keyTag, byte valueTag)
            {
                Kind = kind;
                ElementTag = elementTag;
                KeyTag = keyTag;
                ValueTag = valueTag;
            }
        }

    }
}
