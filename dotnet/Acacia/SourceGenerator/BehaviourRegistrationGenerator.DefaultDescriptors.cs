using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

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

        private static bool TrySerializeAggregateValue(
            IOperation operation,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json
        )
        {
            if (
                targetType is not INamedTypeSymbol aggregateType
                || operation.SemanticModel?.Compilation is not Compilation compilation
                || !TryAnalyzeAggregateType(
                    compilation.Assembly,
                    aggregateType,
                    collectionRole: true,
                    aggregateType.Name,
                    out List<AggregateLeafInfo> leaves,
                    out _
                )
            )
            {
                json = string.Empty;
                return false;
            }

            var leafLookup = leaves.ToDictionary(
                leaf => string.Join(".", leaf.RelativePath),
                leaf => leaf,
                StringComparer.Ordinal
            );
            var defaults = new Dictionary<string, FieldDefaultInfo>(StringComparer.Ordinal);
            if (
                !TryEvaluateAggregateDefaults(
                    aggregateType,
                    operation,
                    constructWhenMissing: false,
                    inheritedInitializer: true,
                    aggregateType.Name,
                    new List<string>(),
                    leafLookup,
                    compilation,
                    defaults,
                    out _
                )
            )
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
                builder.Append(GeneratorStrings.JsonString(path));
                builder.Append(':');
                FieldDefaultInfo value = defaults[path];
                string? encoded = descriptorValues ? value.DescriptorDefaultValueJson : value.DefaultValueJson;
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
            IAssemblySymbol consumer,
            ITypeSymbol targetType,
            bool descriptorValues,
            out string json
        )
        {
            if (
                targetType is not INamedTypeSymbol aggregateType
                || !TryAnalyzeAggregateType(
                    consumer,
                    aggregateType,
                    collectionRole: true,
                    aggregateType.Name,
                    out List<AggregateLeafInfo> leaves,
                    out _
                )
            )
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
                builder.Append(GeneratorStrings.JsonString(string.Join(".", leaf.RelativePath)));
                builder.Append(':');
                if (
                    descriptorValues && TrySerializeDescriptorZero(consumer, leaf.Field.Type, out string descriptorZero)
                )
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

        private static bool TrySerializeDescriptorConstant(object? value, ITypeSymbol targetType, out string json)
        {
            if (value == null)
            {
                json = string.Empty;
                return false;
            }

            // A fixed field holds an enum as its value, so that is what a default states.
            if (targetType.TypeKind == TypeKind.Enum && targetType is INamedTypeSymbol enumType)
                return TrySerializeDescriptorConstant(value, enumType.EnumUnderlyingType!, out json);

            if (targetType.SpecialType == SpecialType.System_Char)
            {
                char character = Convert.ToChar(value, CultureInfo.InvariantCulture);
                if (char.IsSurrogate(character))
                {
                    json = string.Empty;
                    return false;
                }
                json = GeneratorStrings.JsonString(character.ToString());
                return true;
            }

            if (targetType.SpecialType == SpecialType.System_UInt64)
            {
                ulong number = Convert.ToUInt64(value, CultureInfo.InvariantCulture);
                json =
                    number > long.MaxValue
                        ? GeneratorStrings.JsonString(number.ToString(CultureInfo.InvariantCulture))
                        : number.ToString(CultureInfo.InvariantCulture);
                return true;
            }

            return TrySerializeConstant(value, targetType, out json);
        }

        private static bool TrySerializeDescriptorZero(IAssemblySymbol consumer, ITypeSymbol type, out string json)
        {
            if (IsSerializableStructType(type))
                return TrySerializeAggregateZero(consumer, type, descriptorValues: true, out json);
            if (type.IsReferenceType || type is IArrayTypeSymbol)
            {
                json = string.Empty;
                return false;
            }
            if (type.TypeKind == TypeKind.Enum)
                return TrySerializeDescriptorConstant(0, type, out json);
            if (type.SpecialType == SpecialType.System_Char)
            {
                json = GeneratorStrings.JsonString("\0");
                return true;
            }
            json = GetCSharpDefaultValueJson(type);
            return json != "null";
        }

        private static bool TrySerializeConstant(object? value, ITypeSymbol targetType, out string json)
        {
            if (value == null)
            {
                json = "null";
                return targetType.IsReferenceType
                    || targetType is IArrayTypeSymbol
                    || targetType.NullableAnnotation == NullableAnnotation.Annotated;
            }

            if (targetType.TypeKind == TypeKind.Enum && targetType is INamedTypeSymbol enumType)
            {
                if (enumType.EnumUnderlyingType != null)
                    return TrySerializeConstant(value, enumType.EnumUnderlyingType, out json);
            }

            // A constant reaches a mask through its implicit conversion from uint.
            if (IsU32MaskType(targetType))
            {
                bool converted = TryConvertMaskBits(value, out uint bits);
                json = converted ? bits.ToString(CultureInfo.InvariantCulture) : string.Empty;
                return converted;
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
                            json = GeneratorStrings.JsonString(text);
                            return true;
                        }
                        break;
                    case SpecialType.System_Boolean:
                        json = Convert.ToBoolean(value, CultureInfo.InvariantCulture) ? "true" : "false";
                        return true;
                    case SpecialType.System_Char:
                        if (value is char character && char.IsSurrogate(character))
                            break;
                        json = Convert
                            .ToUInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_SByte:
                        json = Convert
                            .ToSByte(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Byte:
                        json = Convert
                            .ToByte(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int16:
                        json = Convert
                            .ToInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt16:
                        json = Convert
                            .ToUInt16(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int32:
                        json = Convert
                            .ToInt32(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt32:
                        json = Convert
                            .ToUInt32(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_Int64:
                        json = Convert
                            .ToInt64(value, CultureInfo.InvariantCulture)
                            .ToString(CultureInfo.InvariantCulture);
                        return true;
                    case SpecialType.System_UInt64:
                        json = Convert
                            .ToUInt64(value, CultureInfo.InvariantCulture)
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
