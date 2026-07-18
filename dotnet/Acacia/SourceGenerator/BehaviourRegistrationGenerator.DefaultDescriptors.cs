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
        private static IOperation UnwrapDefaultOperation(IOperation operation)
        {
            while (true)
            {
                if (operation is IConversionOperation conversion)
                {
                    operation = conversion.Operand;
                    continue;
                }

                if (operation is IParenthesizedOperation parenthesized)
                {
                    operation = parenthesized.Operand;
                    continue;
                }

                return operation;
            }
        }

        private static bool TrySerializeDescriptorDefaultOperation(
            IOperation operation,
            ITypeSymbol targetType,
            out string json)
        {
            operation = UnwrapDefaultOperation(operation);

            if (operation is IDefaultValueOperation)
            {
                if (IsSerializableStructType(targetType))
                    return TrySerializeAggregateZero(targetType, descriptorValues: true, out json);
                return TrySerializeDescriptorZero(targetType, out json);
            }

            if (operation.ConstantValue.HasValue)
                return TrySerializeDescriptorConstant(operation.ConstantValue.Value, targetType, out json);

            if (targetType.SpecialType == SpecialType.System_String &&
                operation is IFieldReferenceOperation stringField &&
                stringField.Field.IsStatic &&
                stringField.Field.Name == "Empty" &&
                stringField.Field.ContainingType.SpecialType == SpecialType.System_String)
            {
                json = "\"\"";
                return true;
            }

            if (TrySerializeKnownNumericsValue(operation, targetType, out json))
                return true;

            if (IsSerializableStructType(targetType) &&
                TrySerializeAggregateValue(operation, targetType, descriptorValues: true, out json))
            {
                return true;
            }

            if (operation is ICollectionExpressionOperation collectionExpression)
            {
                return TrySerializeCollectionExpression(
                    collectionExpression,
                    targetType,
                    descriptorValues: true,
                    out json);
            }

            if (targetType is IArrayTypeSymbol arrayType)
            {
                if (operation is IArrayInitializerOperation arrayInitializer)
                    return TrySerializeDescriptorSequence(
                        arrayInitializer.ElementValues,
                        arrayType.ElementType,
                        out json);

                if (operation is IArrayCreationOperation arrayCreation)
                    return TrySerializeDescriptorArrayCreation(arrayCreation, arrayType, out json);
                if (operation is IInvocationOperation invocation &&
                    invocation.TargetMethod.Name == "Empty" &&
                    invocation.TargetMethod.ContainingType.SpecialType == SpecialType.System_Array &&
                    invocation.Arguments.Length == 0)
                {
                    json = "[]";
                    return true;
                }
            }

            if (IsListType(targetType, out ITypeSymbol? elementType) &&
                operation is IObjectCreationOperation listCreation)
            {
                return TrySerializeDescriptorListCreation(listCreation, elementType!, out json);
            }

            if (IsDictionaryType(targetType, out ITypeSymbol? keyType, out ITypeSymbol? valueType) &&
                operation is IObjectCreationOperation dictionaryCreation)
            {
                return TrySerializeDictionaryCreation(
                    dictionaryCreation,
                    keyType!,
                    valueType!,
                    descriptorValues: true,
                    out json);
            }

            if (IsHashSetType(targetType, out ITypeSymbol? setElementType) &&
                operation is IObjectCreationOperation hashSetCreation)
            {
                return TrySerializeHashSetCreation(
                    hashSetCreation,
                    setElementType!,
                    descriptorValues: true,
                    out json);
            }

            json = string.Empty;
            return false;
        }

        private static bool TrySerializeAggregateValue(
            IOperation operation,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json)
        {
            if (targetType is not INamedTypeSymbol aggregateType ||
                operation.SemanticModel?.Compilation is not Compilation compilation ||
                !TryAnalyzeAggregateType(
                    aggregateType,
                    collectionRole: true,
                    aggregateType.Name,
                    out List<AggregateLeafInfo> leaves,
                    out _))
            {
                json = string.Empty;
                return false;
            }

            var leafLookup = leaves.ToDictionary(
                leaf => string.Join(".", leaf.RelativePath),
                leaf => leaf,
                StringComparer.Ordinal);
            var defaults = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            if (!TryEvaluateAggregateDefaults(
                aggregateType,
                operation,
                constructWhenMissing: false,
                inheritedInitializer: true,
                aggregateType.Name,
                new List<string>(),
                leafLookup,
                compilation,
                defaults,
                out _))
            {
                json = string.Empty;
                return false;
            }

            var builder = new StringBuilder();
            builder.Append('{');
            for (int i = 0; i < leaves.Count; i++)
            {
                if (i > 0)
                    builder.Append(',');
                string path = string.Join(".", leaves[i].RelativePath);
                builder.Append(JsonString(path));
                builder.Append(':');
                FieldDefaultInfo value = defaults[path];
                string? encoded = descriptorValues
                    ? value.DescriptorDefaultValueJson
                    : value.DefaultValueJson;
                if (encoded == null)
                {
                    json = string.Empty;
                    return false;
                }
                builder.Append(encoded);
            }
            builder.Append('}');
            json = builder.ToString();
            return true;
        }

        private static bool TrySerializeAggregateZero(
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json)
        {
            if (targetType is not INamedTypeSymbol aggregateType ||
                !TryAnalyzeAggregateType(
                    aggregateType,
                    collectionRole: true,
                    aggregateType.Name,
                    out List<AggregateLeafInfo> leaves,
                    out _))
            {
                json = string.Empty;
                return false;
            }

            var builder = new StringBuilder();
            builder.Append('{');
            for (int i = 0; i < leaves.Count; i++)
            {
                if (i > 0)
                    builder.Append(',');
                AggregateLeafInfo leaf = leaves[i];
                builder.Append(JsonString(string.Join(".", leaf.RelativePath)));
                builder.Append(':');
                if (descriptorValues &&
                    TrySerializeDescriptorZero(leaf.Field.Type, out string descriptorZero))
                {
                    builder.Append(descriptorZero);
                }
                else
                {
                    builder.Append(GetCSharpDefaultValueJson(leaf.Field.Type));
                }
            }
            builder.Append('}');
            json = builder.ToString();
            return true;
        }

        private static bool TrySerializeDescriptorConstant(
            object? value,
            ITypeSymbol targetType,
            out string json)
        {
            if (value == null)
            {
                json = string.Empty;
                return false;
            }

            if (targetType.TypeKind == TypeKind.Enum && targetType is INamedTypeSymbol enumType)
            {
                foreach (IFieldSymbol member in enumType.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!member.HasConstantValue || member.ConstantValue == null)
                        continue;
                    if (TrySerializeConstant(member.ConstantValue, enumType.EnumUnderlyingType!, out string memberJson) &&
                        TrySerializeConstant(value, enumType.EnumUnderlyingType!, out string valueJson) &&
                        memberJson == valueJson)
                    {
                        json = JsonString(member.Name);
                        return true;
                    }
                }
                json = string.Empty;
                return false;
            }

            if (targetType.SpecialType == SpecialType.System_Char)
            {
                char character = Convert.ToChar(value, CultureInfo.InvariantCulture);
                if (char.IsSurrogate(character))
                {
                    json = string.Empty;
                    return false;
                }
                json = JsonString(character.ToString());
                return true;
            }

            if (targetType.SpecialType == SpecialType.System_UInt64)
            {
                ulong number = Convert.ToUInt64(value, CultureInfo.InvariantCulture);
                json = number > long.MaxValue
                    ? JsonString(number.ToString(CultureInfo.InvariantCulture))
                    : number.ToString(CultureInfo.InvariantCulture);
                return true;
            }

            return TrySerializeConstant(value, targetType, out json);
        }

        private static bool TrySerializeDescriptorZero(ITypeSymbol type, out string json)
        {
            if (IsSerializableStructType(type))
                return TrySerializeAggregateZero(type, descriptorValues: true, out json);
            if (type.IsReferenceType || type is IArrayTypeSymbol)
            {
                json = string.Empty;
                return false;
            }
            if (type.TypeKind == TypeKind.Enum)
                return TrySerializeDescriptorConstant(0, type, out json);
            if (type.SpecialType == SpecialType.System_Char)
            {
                json = JsonString("\0");
                return true;
            }
            json = GetCSharpDefaultValueJson(type);
            return json != "null";
        }

        private static bool TrySerializeDescriptorArrayCreation(
            IArrayCreationOperation creation,
            IArrayTypeSymbol arrayType,
            out string json)
        {
            if (creation.Initializer != null)
                return TrySerializeDescriptorSequence(
                    creation.Initializer.ElementValues, arrayType.ElementType, out json);

            if (creation.DimensionSizes.Length == 1)
            {
                IOperation dimension = UnwrapDefaultOperation(creation.DimensionSizes[0]);
                if (dimension.ConstantValue.HasValue && dimension.ConstantValue.Value != null)
                {
                    int length;
                    try
                    {
                        length = Convert.ToInt32(dimension.ConstantValue.Value, CultureInfo.InvariantCulture);
                    }
                    catch (Exception)
                    {
                        json = string.Empty;
                        return false;
                    }
                    if (length >= 0 && length <= 65536)
                    {
                        if (length == 0)
                        {
                            json = "[]";
                            return true;
                        }
                        if (TrySerializeDescriptorZero(arrayType.ElementType, out string element))
                        {
                            json = "[" + string.Join(",", Enumerable.Repeat(element, length)) + "]";
                            return true;
                        }
                    }
                }
            }
            json = string.Empty;
            return false;
        }

        private static bool TrySerializeDescriptorListCreation(
            IObjectCreationOperation creation,
            ITypeSymbol elementType,
            out string json)
        {
            if (creation.Initializer != null && creation.Initializer.Initializers.Length > 0)
            {
                var elements = new List<IOperation>();
                foreach (IOperation initializer in creation.Initializer.Initializers)
                {
                    if (initializer is not IInvocationOperation addCall || addCall.Arguments.Length != 1)
                    {
                        json = string.Empty;
                        return false;
                    }
                    elements.Add(addCall.Arguments[0].Value);
                }
                return TrySerializeDescriptorSequence(elements, elementType, out json);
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
                if (source is IArrayCreationOperation arrayCreation && arrayCreation.Initializer != null)
                    return TrySerializeDescriptorSequence(
                        arrayCreation.Initializer.ElementValues, elementType, out json);
            }
            json = string.Empty;
            return false;
        }

        private static bool TrySerializeDescriptorSequence(
            IEnumerable<IOperation> elements,
            ITypeSymbol elementType,
            out string json)
        {
            var values = new List<string>();
            foreach (IOperation element in elements)
            {
                if (!TrySerializeDescriptorDefaultOperation(element, elementType, out string value))
                {
                    json = string.Empty;
                    return false;
                }
                values.Add(value);
            }
            json = "[" + string.Join(",", values) + "]";
            return true;
        }

        private static bool TrySerializeConstant(object? value, ITypeSymbol targetType, out string json)
        {
            if (value == null)
            {
                json = "null";
                return targetType.IsReferenceType ||
                    targetType is IArrayTypeSymbol ||
                    targetType.NullableAnnotation == NullableAnnotation.Annotated;
            }

            if (targetType.TypeKind == TypeKind.Enum && targetType is INamedTypeSymbol enumType)
            {
                if (enumType.EnumUnderlyingType != null)
                    return TrySerializeConstant(value, enumType.EnumUnderlyingType, out json);
            }

            try
            {
                switch (targetType.SpecialType)
                {
                    case SpecialType.System_String:
                        if (value is string text)
                        {
                            if (!IsWellFormedUtf16(text))
                                break;
                            json = JsonString(text);
                            return true;
                        }
                        break;
                    case SpecialType.System_Boolean:
                        json = Convert.ToBoolean(value, CultureInfo.InvariantCulture) ? "true" : "false";
                        return true;
                    case SpecialType.System_Char:
                        if (value is char character && char.IsSurrogate(character))
                            break;
                        json = Convert.ToUInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_SByte:
                        json = Convert.ToSByte(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Byte:
                        json = Convert.ToByte(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int16:
                        json = Convert.ToInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt16:
                        json = Convert.ToUInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int32:
                        json = Convert.ToInt32(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt32:
                        json = Convert.ToUInt32(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int64:
                        json = Convert.ToInt64(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt64:
                        json = Convert.ToUInt64(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Single:
                        {
                            float number = Convert.ToSingle(value, CultureInfo.InvariantCulture);
                            if (float.IsNaN(number) || float.IsInfinity(number))
                                break;
                            json = EnsureJsonFloatingPoint(number.ToString("R", CultureInfo.InvariantCulture));
                            return true;
                        }
                    case SpecialType.System_Double:
                        {
                            double number = Convert.ToDouble(value, CultureInfo.InvariantCulture);
                            if (double.IsNaN(number) || double.IsInfinity(number))
                                break;
                            json = EnsureJsonFloatingPoint(number.ToString("R", CultureInfo.InvariantCulture));
                            return true;
                        }
                }
            }
            catch (Exception)
            {
                // A constant conversion outside the declared field's representable
                // range is not a deterministic supported initializer.
            }

            json = string.Empty;
            return false;
        }

    }
}
