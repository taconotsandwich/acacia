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
        private static string EnsureJsonFloatingPoint(string value)
        {
            if (value.IndexOf('.') < 0 &&
                value.IndexOf('e') < 0 &&
                value.IndexOf('E') < 0)
            {
                return value + ".0";
            }
            return value;
        }

        private static bool IsWellFormedUtf16(string value)
        {
            for (int i = 0; i < value.Length; i++)
            {
                char character = value[i];
                if (char.IsHighSurrogate(character))
                {
                    if (i + 1 >= value.Length || !char.IsLowSurrogate(value[i + 1]))
                        return false;
                    i++;
                }
                else if (char.IsLowSurrogate(character))
                {
                    return false;
                }
            }
            return true;
        }

        private static bool TrySerializeKnownNumericsValue(
            IOperation operation,
            ITypeSymbol targetType,
            out string json)
        {
            string fullTypeName = targetType.ToDisplayString(ClrTypeFormat)
                .Replace("global::", string.Empty);
            if (fullTypeName != "System.Numerics.Vector2" &&
                fullTypeName != "System.Numerics.Vector3" &&
                fullTypeName != "System.Numerics.Vector4" &&
                fullTypeName != "System.Numerics.Quaternion")
            {
                json = string.Empty;
                return false;
            }

            if (operation is IPropertyReferenceOperation propertyReference &&
                propertyReference.Property.IsStatic &&
                propertyReference.Property.ContainingType.ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) == fullTypeName &&
                TryGetKnownNumericsProperty(fullTypeName, propertyReference.Property.Name, out json))
            {
                return true;
            }

            if (operation is not IObjectCreationOperation creation)
            {
                json = string.Empty;
                return false;
            }

            if (creation.Arguments.Length == 0)
            {
                json = GetCSharpDefaultValueJson(targetType);
                return true;
            }

            var values = new List<string>();
            foreach (IArgumentOperation argument in creation.Arguments)
            {
                string argumentType = argument.Parameter?.Type
                    .ToDisplayString(ClrTypeFormat)
                    .Replace("global::", string.Empty) ?? string.Empty;
                if (argumentType == "System.Numerics.Vector2" ||
                    argumentType == "System.Numerics.Vector3" ||
                    argumentType == "System.Numerics.Vector4")
                {
                    if (!TrySerializeKnownNumericsValue(
                            argument.Value,
                            argument.Parameter!.Type,
                            out string nestedJson) ||
                        !TryGetSerializedVectorComponents(nestedJson, out string[] nestedValues))
                    {
                        json = string.Empty;
                        return false;
                    }
                    values.AddRange(nestedValues);
                    continue;
                }

                if (!TrySerializeFloatingArgument(argument.Value, out string value))
                {
                    json = string.Empty;
                    return false;
                }
                values.Add(value);
            }

            int componentCount = fullTypeName == "System.Numerics.Vector2" ? 2 :
                fullTypeName == "System.Numerics.Vector3" ? 3 : 4;
            if (values.Count == 1 && fullTypeName != "System.Numerics.Quaternion")
            {
                while (values.Count < componentCount)
                    values.Add(values[0]);
            }

            if (values.Count != componentCount)
            {
                json = string.Empty;
                return false;
            }

            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TryGetSerializedVectorComponents(
            string serializedValue,
            out string[] components)
        {
            if (serializedValue.Length < 2 ||
                serializedValue[0] != '[' ||
                serializedValue[serializedValue.Length - 1] != ']')
            {
                components = Array.Empty<string>();
                return false;
            }

            components = serializedValue
                .Substring(1, serializedValue.Length - 2)
                .Split(',');
            return components.Length > 0;
        }

        private static bool TryGetKnownNumericsProperty(
            string fullTypeName,
            string propertyName,
            out string json)
        {
            if (fullTypeName == "System.Numerics.Quaternion" && propertyName == "Identity")
            {
                json = "[0.0,0.0,0.0,1.0]";
                return true;
            }

            int componentCount = fullTypeName == "System.Numerics.Vector2" ? 2 :
                fullTypeName == "System.Numerics.Vector3" ? 3 : 4;
            if (propertyName == "Zero")
            {
                json = "[" + string.Join(",", Enumerable.Repeat("0.0", componentCount)) + "]";
                return true;
            }
            if (propertyName == "One")
            {
                json = "[" + string.Join(",", Enumerable.Repeat("1.0", componentCount)) + "]";
                return true;
            }

            int unitIndex;
            switch (propertyName)
            {
                case "UnitX": unitIndex = 0; break;
                case "UnitY": unitIndex = 1; break;
                case "UnitZ": unitIndex = 2; break;
                case "UnitW": unitIndex = 3; break;
                default:
                    json = string.Empty;
                    return false;
            }

            if (unitIndex >= componentCount)
            {
                json = string.Empty;
                return false;
            }

            var components = Enumerable.Repeat("0.0", componentCount).ToArray();
            components[unitIndex] = "1.0";
            json = "[" + string.Join(",", components) + "]";
            return true;
        }

        private static bool TrySerializeFloatingArgument(IOperation operation, out string json)
        {
            operation = UnwrapDefaultOperation(operation);
            if (!operation.ConstantValue.HasValue || operation.ConstantValue.Value == null)
            {
                json = string.Empty;
                return false;
            }

            try
            {
                float number = Convert.ToSingle(operation.ConstantValue.Value, CultureInfo.InvariantCulture);
                if (float.IsNaN(number) || float.IsInfinity(number))
                {
                    json = string.Empty;
                    return false;
                }
                json = EnsureJsonFloatingPoint(number.ToString("R", CultureInfo.InvariantCulture));
                return true;
            }
            catch (Exception)
            {
                json = string.Empty;
                return false;
            }
        }

        private static bool TrySerializeArrayCreation(
            IArrayCreationOperation creation,
            IArrayTypeSymbol arrayType,
            out string json)
        {
            if (creation.Initializer != null)
            {
                return TrySerializeSequence(
                    creation.Initializer.ElementValues,
                    arrayType.ElementType,
                    out json);
            }

            if (creation.DimensionSizes.Length == 1)
            {
                IOperation dimension = UnwrapDefaultOperation(creation.DimensionSizes[0]);
                if (dimension.ConstantValue.HasValue &&
                    dimension.ConstantValue.Value != null)
                {
                    try
                    {
                        int length = Convert.ToInt32(
                            dimension.ConstantValue.Value,
                            CultureInfo.InvariantCulture);
                        if (length >= 0 && length <= 65536)
                        {
                            string elementDefault = IsSerializableStructType(arrayType.ElementType) &&
                                TrySerializeAggregateZero(
                                    arrayType.ElementType,
                                    descriptorValues: false,
                                    out string aggregateDefault)
                                ? aggregateDefault
                                : GetCSharpDefaultValueJson(arrayType.ElementType);
                            json = "[" + string.Join(",", Enumerable.Repeat(elementDefault, length)) + "]";
                            return true;
                        }
                    }
                    catch (Exception)
                    {
                    }
                }
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeListCreation(
            IObjectCreationOperation creation,
            ITypeSymbol elementType,
            out string json)
        {
            if (creation.Initializer != null && creation.Initializer.Initializers.Length > 0)
            {
                var elements = new List<IOperation>();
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
                return TrySerializeSequence(elements, elementType, out json);
            }

            if (creation.Arguments.Length == 0 ||
                (creation.Arguments.Length == 1 &&
                    creation.Arguments[0].Parameter?.Type.SpecialType == SpecialType.System_Int32))
            {
                json = "[]";
                return true;
            }

            if (creation.Arguments.Length == 1)
            {
                IOperation source = UnwrapDefaultOperation(creation.Arguments[0].Value);
                if (source is IArrayCreationOperation arrayCreation &&
                    arrayCreation.Initializer != null)
                {
                    return TrySerializeSequence(
                        arrayCreation.Initializer.ElementValues,
                        elementType,
                        out json);
                }
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeSequence(
            IEnumerable<IOperation> elements,
            ITypeSymbol elementType,
            out string json)
        {
            var values = new List<string>();
            foreach (IOperation element in elements)
            {
                if (!TrySerializeDefaultOperation(element, elementType, out string value))
                {
                    json = string.Empty;
                    return false;
                }
                values.Add(value);
            }
            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TrySerializeCollectionExpression(
            ICollectionExpressionOperation collection,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json)
        {
            if (collection.Elements.Any(element => element is ISpreadOperation))
            {
                json = string.Empty;
                return false;
            }

            if (targetType is IArrayTypeSymbol arrayType)
            {
                return descriptorValues
                    ? TrySerializeDescriptorSequence(
                        collection.Elements,
                        arrayType.ElementType,
                        out json)
                    : TrySerializeSequence(
                        collection.Elements,
                        arrayType.ElementType,
                        out json);
            }

            if (IsListType(targetType, out ITypeSymbol? listElementType))
            {
                return descriptorValues
                    ? TrySerializeDescriptorSequence(
                        collection.Elements,
                        listElementType!,
                        out json)
                    : TrySerializeSequence(
                        collection.Elements,
                        listElementType!,
                        out json);
            }

            if (IsHashSetType(targetType, out ITypeSymbol? setElementType))
            {
                return TrySerializeHashSetElements(
                    collection.Elements,
                    setElementType!,
                    descriptorValues,
                    out json);
            }

            if (IsDictionaryType(targetType, out _, out _) && collection.Elements.Length == 0)
            {
                json = "[]";
                return true;
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeDictionaryCreation(
            IObjectCreationOperation creation,
            ITypeSymbol keyType,
            ITypeSymbol valueType,
            bool descriptorValues,
            out string json)
        {
            if (!HasDefaultCollectionConstructor(creation))
            {
                json = string.Empty;
                return false;
            }

            var pairs = new List<string>();
            var pairPositions = new Dictionary<string, int>(StringComparer.Ordinal);
            if (creation.Initializer != null)
            {
                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    IOperation? keyOperation = null;
                    IOperation? valueOperation = null;
                    bool isAddInitializer = false;
                    if (initializer is IInvocationOperation addCall && addCall.Arguments.Length == 2)
                    {
                        keyOperation = addCall.Arguments[0].Value;
                        valueOperation = addCall.Arguments[1].Value;
                        isAddInitializer = true;
                    }
                    else if (initializer is ISimpleAssignmentOperation assignment &&
                        UnwrapDefaultOperation(assignment.Target) is IPropertyReferenceOperation indexer &&
                        indexer.Arguments.Length == 1)
                    {
                        keyOperation = indexer.Arguments[0].Value;
                        valueOperation = assignment.Value;
                    }

                    if (keyOperation == null ||
                        valueOperation == null ||
                        !TrySerializeCollectionElement(
                            keyOperation,
                            keyType,
                            descriptorValues,
                            out string keyJson) ||
                        !TrySerializeCollectionElement(
                            valueOperation,
                            valueType,
                            descriptorValues,
                            out string valueJson))
                    {
                        json = string.Empty;
                        return false;
                    }

                    string canonicalKey = CanonicalHashCollectionValue(
                        keyOperation,
                        keyType,
                        keyJson);
                    if (isAddInitializer && pairPositions.ContainsKey(canonicalKey))
                    {
                        json = string.Empty;
                        return false;
                    }

                    string pairJson = descriptorValues
                        ? "{\"Key\":" + keyJson + ",\"Value\":" + valueJson + "}"
                        : "[" + keyJson + "," + valueJson + "]";
                    if (pairPositions.TryGetValue(canonicalKey, out int pairIndex))
                    {
                        pairs[pairIndex] = pairJson;
                    }
                    else
                    {
                        pairPositions.Add(canonicalKey, pairs.Count);
                        pairs.Add(pairJson);
                    }
                }
            }

            json = "[" + string.Join(",", pairs) + "]";
            return true;
        }

    }
}
