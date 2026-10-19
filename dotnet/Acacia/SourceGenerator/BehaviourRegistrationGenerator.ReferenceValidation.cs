using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static void ReportReferenceViolations(
            SourceProductionContext context,
            IReadOnlyList<BehaviourInfo> behaviours)
        {
            var reported = new HashSet<string>(StringComparer.Ordinal);
            foreach (ReferenceViolation violation in behaviours
                .SelectMany(behaviour => behaviour.ReferenceViolations))
            {
                string key = violation.Kind + "\u001f" + violation.FieldName + "\u001f" +
                    violation.Detail + "\u001f" + violation.ImplementationName + "\u001f" +
                    violation.Location.SourceTree?.FilePath + "\u001f" + violation.Location.SourceSpan;
                if (!reported.Add(key))
                    continue;

                switch (violation.Kind)
                {
                    case ReferenceViolationKind.StructImplementation:
                        context.ReportDiagnostic(Diagnostic.Create(
                            ReferenceStructImplementationRule,
                            violation.Location,
                            violation.FieldName,
                            violation.ImplementationName ?? violation.FieldName));
                        break;
                    case ReferenceViolationKind.UnsupportedContract:
                        context.ReportDiagnostic(Diagnostic.Create(
                            UnsupportedReferenceContractRule,
                            violation.Location,
                            violation.FieldName,
                            violation.Detail));
                        break;
                    case ReferenceViolationKind.InvalidInitializer:
                        context.ReportDiagnostic(Diagnostic.Create(
                            InvalidReferenceInitializerRule,
                            violation.Location,
                            violation.FieldName));
                        break;
                }
            }
        }

        private static bool HasReferenceAttribute(IFieldSymbol field)
            => field.GetAttributes().Any(IsReferenceAttribute);

        private static bool IsReferenceAttribute(AttributeData attribute)
            => IsExactEngineType(attribute.AttributeClass, "ReferenceAttribute");

        private static Location ReferenceAttributeLocation(IFieldSymbol field)
        {
            AttributeData? attribute = field.GetAttributes().FirstOrDefault(IsReferenceAttribute);
            return attribute?.ApplicationSyntaxReference?.GetSyntax().GetLocation() ??
                SymbolLocation(field);
        }

        private static bool IsDirectReferenceType(ITypeSymbol type)
            => type.TypeKind == TypeKind.Class || type.TypeKind == TypeKind.Interface;

        private static bool ContainsOpenType(ITypeSymbol type)
        {
            if (type is ITypeParameterSymbol)
                return true;
            if (type is IArrayTypeSymbol array)
                return ContainsOpenType(array.ElementType);
            if (type is not INamedTypeSymbol named)
                return false;
            if (named.IsUnboundGenericType)
                return true;
            if (named.ContainingType is not null && ContainsOpenType(named.ContainingType))
                return true;
            return named.TypeArguments.Any(ContainsOpenType);
        }

        private static bool IsDirectReferenceFieldType(ITypeSymbol type)
            => IsDirectReferenceType(type) &&
                type is not IArrayTypeSymbol &&
                !IsListType(type, out _) &&
                !IsHashSetType(type, out _) &&
                !IsDictionaryType(type, out _, out _);

        private static bool IsAssignableTo(INamedTypeSymbol candidate, ITypeSymbol contract)
        {
            if (SymbolEqualityComparer.Default.Equals(candidate, contract))
                return true;
            if (contract.TypeKind == TypeKind.Interface)
            {
                return candidate.AllInterfaces.Any(
                    implemented => SymbolEqualityComparer.Default.Equals(implemented, contract));
            }

            INamedTypeSymbol? current = candidate.BaseType;
            while (current != null)
            {
                if (SymbolEqualityComparer.Default.Equals(current, contract))
                    return true;
                current = current.BaseType;
            }
            return false;
        }

        private static IEnumerable<INamedTypeSymbol> EnumerateCompilationTypes(INamespaceSymbol root)
        {
            foreach (INamedTypeSymbol type in root.GetTypeMembers())
            {
                foreach (INamedTypeSymbol nested in EnumerateTypeAndNestedTypes(type))
                    yield return nested;
            }
            foreach (INamespaceSymbol child in root.GetNamespaceMembers())
            {
                foreach (INamedTypeSymbol type in EnumerateCompilationTypes(child))
                    yield return type;
            }
        }

        private static IEnumerable<INamedTypeSymbol> EnumerateTypeAndNestedTypes(INamedTypeSymbol type)
        {
            yield return type;
            foreach (INamedTypeSymbol nested in type.GetTypeMembers())
            {
                foreach (INamedTypeSymbol descendant in EnumerateTypeAndNestedTypes(nested))
                    yield return descendant;
            }
        }

        private static bool HasAccessibleParameterlessConstructor(INamedTypeSymbol type)
        {
            INamedTypeSymbol? current = type;
            while (current != null)
            {
                if (!IsAssemblyAccessible(current.DeclaredAccessibility))
                    return false;
                current = current.ContainingType;
            }
            return type.InstanceConstructors.Any(constructor =>
                constructor.Parameters.Length == 0 &&
                IsAssemblyAccessible(constructor.DeclaredAccessibility));
        }

        private static bool IsAssemblyAccessible(Accessibility accessibility)
            => accessibility == Accessibility.Public ||
               accessibility == Accessibility.Internal ||
               accessibility == Accessibility.ProtectedOrInternal;

        private static string DisplayType(ITypeSymbol type)
            => type.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);

        private static Location SymbolLocation(ISymbol symbol)
            => symbol.Locations.FirstOrDefault(location => location.IsInSource) ?? Location.None;

        private static readonly Dictionary<string, string> SerializablePrimitiveCategories = new Dictionary<string, string>
        {
            { "System.Int32", "int" },
            { "System.Single", "float" },
            { "System.Double", "double" },
            { "System.Boolean", "bool" },
            { "System.Int64", "long" },
            { "System.Byte", "byte" },
            { "System.SByte", "sbyte" },
            { "System.Char", "char" },
            { "System.Int16", "short" },
            { "System.UInt16", "ushort" },
            { "System.UInt32", "uint" },
            { "System.UInt64", "ulong" },
            { "System.String", "string" },
        };

        private static readonly Dictionary<string, string> SerializableMathCategories = new Dictionary<string, string>
        {
            { "System.Numerics.Vector2", "Vector2" },
            { "System.Numerics.Vector3", "Vector3" },
            { "System.Numerics.Vector4", "Vector4" },
            { "System.Numerics.Quaternion", "Quaternion" },
            { "System.Numerics.Matrix4x4", "Matrix4x4" },
        };

        private static readonly Dictionary<string, string> SerializableEngineCategories = new Dictionary<string, string>
        {
            { "Acacia.Engine.Mathematics.Color", "Color" },
            { "Acacia.Engine.Mathematics.Color32", "Color32" },
            { "Acacia.Engine.Mathematics.Rect", "Rect" },
            { "Acacia.Engine.Mathematics.RangeInt", "RangeInt" },
        };

        /// <summary>
        /// Collects ALL serializable fields for NativeAOT hot-reload serialization.
        /// </summary>
        private static List<SerializableFieldInfo> CollectSerializableFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            ReferenceModelBuilder? referenceBuilder = null)
        {
            List<SerializableFieldInfo> fields = new List<SerializableFieldInfo>();
            HashSet<string> seenNames = new HashSet<string>();
            INamedTypeSymbol? current = symbol;
            while (current != null && !IsExactEngineType(current, BehaviourName))
            {
                bool isDerived = !SymbolEqualityComparer.Default.Equals(current, symbol);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is not IFieldSymbol field)
                        continue;
                    if (field.IsStatic || field.IsConst)
                        continue;
                    if (field.IsReadOnly)
                        continue;

                    // Skip fields already seen in a derived class (handles `new` hiding)
                    if (!seenNames.Add(field.Name))
                        continue;

                    if (HasAttribute(field, "NonSerializedAttribute"))
                        continue;

                    bool isPublic = field.DeclaredAccessibility == Accessibility.Public;
                    bool hasSerializeField = HasAttribute(field, "SerializeFieldAttribute");

                    // Inherited non-public serialized fields must be protected so generated partial
                    // accessors on the derived script can reach them.
                    if (isDerived)
                    {
                        if (!isPublic && !(hasSerializeField && IsInheritedFieldAccessible(field)))
                            continue;
                    }
                    else
                    {
                        if (!isPublic && !hasSerializeField)
                            continue;
                    }

                    string codeTypeName = field.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    string fullTypeName = field.Type.ToDisplayString(ClrTypeFormat)
                        .Replace("global::", string.Empty);

                    ReferenceContractInfo? referenceContract =
                        referenceBuilder?.AnalyzeField(field);
                    if (HasReferenceAttribute(field) && referenceContract == null)
                        continue;

                    SerializableFieldInfo? info = ClassifySerializableField(
                        field.Name,
                        codeTypeName,
                        fullTypeName,
                        field.Type,
                        useAccessor: RequiresFieldAccessor(field),
                        referenceContract: referenceContract,
                        referenceBuilder: referenceBuilder);
                    if (info != null)
                    {
                        bool hasAggregateContract = IsSerializableAggregateType(field.Type) ||
                            GetCollectionAggregateRoles(field.Type).Count > 0;
                        bool isAggregateNativeBacked = field.Type is INamedTypeSymbol aggregateType &&
                            IsSerializableAggregateType(field.Type) &&
                            TryAnalyzeAggregateType(
                                aggregateType,
                                collectionRole: false,
                                field.Name,
                                out _,
                                out _,
                                referenceBuilder);
                        info.SetNativeBacked(
                            IsFixedNativeField(field) || referenceContract != null ||
                                IsNativeBackedDynamicField(info) ||
                                isAggregateNativeBacked || hasAggregateContract);
                        FieldDefaultInfo fieldDefault = GetFieldDefaultInfo(field, compilation);
                        info.SetDefaultValue(
                            fieldDefault.HasInitializer,
                            fieldDefault.DefaultValueJson,
                            fieldDefault.DescriptorDefaultValueJson);
                        List<FieldAttributeData> fieldAttrs = CollectFieldAttributes(field);
                        if (fieldAttrs.Count > 0)
                        {
                            info.Attributes.AddRange(fieldAttrs);
                        }
                        fields.Add(info);
                    }
                }
                current = current.BaseType;
            }
            return fields;
        }

        private static bool IsInheritedFieldAccessible(IFieldSymbol field)
        {
            switch (field.DeclaredAccessibility)
            {
                case Accessibility.Protected:
                case Accessibility.ProtectedOrInternal:
                    return true;
                default:
                    return false;
            }
        }

        /// <summary>
        /// Known property attribute names mapped to their kind string and constructor parameter names.
        /// The parameter names must match the order of constructor arguments in the attribute definition.
        /// </summary>
        private static readonly Dictionary<string, (string Kind, string[] ParamNames)> KnownPropertyAttributes =
            new Dictionary<string, (string Kind, string[] ParamNames)>
            {
                { "RangeAttribute", ("Range", new[] { "min", "max" }) },
                { "MinAttribute", ("Min", new[] { "value" }) },
                { "MaxAttribute", ("Max", new[] { "value" }) },
                { "DelayedAttribute", ("Delayed", Array.Empty<string>()) },
                { "HeaderAttribute", ("Header", new[] { "text" }) },
                { "SpaceAttribute", ("Space", new[] { "height" }) },
                { "TooltipAttribute", ("Tooltip", new[] { "text" }) },
                { "InspectorNameAttribute", ("InspectorName", new[] { "displayName" }) },
                { "InspectorOrderAttribute", ("InspectorOrder", new[] { "order" }) },
                { "TextAreaAttribute", ("TextArea", new[] { "minLines", "maxLines" }) },
                { "ColorUsageAttribute", ("ColorUsage", new[] { "showAlpha", "hdr" }) },
                { "AssetReferenceAttribute", ("AssetReference", new[] { "assetType" }) },
                { "ShowIfAttribute", ("ShowIf", new[] { "conditionField" }) },
                { "ReadOnlyAttribute", ("ReadOnly", Array.Empty<string>()) },
                { "HideInInspectorAttribute", ("HideInInspector", Array.Empty<string>()) },
                { "GroupAttribute", ("Group", new[] { "label" }) },
                { "EndGroupAttribute", ("EndGroup", Array.Empty<string>()) },
                { "FilePathAttribute", ("FilePath", new[] { "filter" }) },
                { "DirPathAttribute", ("DirPath", Array.Empty<string>()) },
                { "BitmaskAttribute", ("Flags", new[] { "names" }) },
            };

        /// <summary>
        /// Collects property attribute metadata from a field symbol: the known engine inspector
        /// attributes by their kind, and every <c>InspectorAttribute</c> subclass by its
        /// descriptor key, each with its argument values.
        /// </summary>
        private static List<FieldAttributeData> CollectFieldAttributes(IFieldSymbol field)
        {
            var result = new List<FieldAttributeData>();
            foreach (var attr in field.GetAttributes())
            {
                INamedTypeSymbol? attrClass = attr.AttributeClass;
                if (attrClass == null)
                    continue;

                if (KnownPropertyAttributes.TryGetValue(attrClass.Name, out var info) &&
                    IsExactEngineType(attrClass, attrClass.Name))
                {
                    result.Add(FieldAttributeFrom(info.Kind, attr, info.ParamNames, includeNamed: false));
                }
                else if (InheritsFrom(attrClass, "InspectorAttribute"))
                {
                    string[] paramNames = attr.AttributeConstructor?.Parameters
                        .Select(parameter => parameter.Name)
                        .ToArray() ?? Array.Empty<string>();
                    string fullName = attrClass.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                    result.Add(FieldAttributeFrom(ScriptDescriptorKey(fullName), attr, paramNames, includeNamed: true));
                }
            }
            return result;
        }

        // The constructor arguments by `paramNames`, then (for a project's own
        // attribute) the named arguments by their member names.
        private static FieldAttributeData FieldAttributeFrom(
            string kind,
            AttributeData attr,
            string[] paramNames,
            bool includeNamed)
        {
            var parameters = new Dictionary<string, string>();
            var jsonParameters = new Dictionary<string, string>();
            void Add(string name, TypedConstant arg)
            {
                string? literal = TypedConstantToLiteral(arg);
                if (literal != null)
                {
                    parameters[name] = literal;
                }
                string? json = TypedConstantToJson(arg);
                if (json != null)
                {
                    jsonParameters[name] = json;
                }
            }

            for (int i = 0; i < attr.ConstructorArguments.Length && i < paramNames.Length; i++)
            {
                Add(paramNames[i], attr.ConstructorArguments[i]);
            }
            if (includeNamed)
            {
                foreach (KeyValuePair<string, TypedConstant> named in attr.NamedArguments)
                {
                    Add(named.Key, named.Value);
                }
            }

            return new FieldAttributeData(kind, parameters, jsonParameters);
        }

        /// <summary>
        /// Converts a Roslyn TypedConstant to a C# literal string suitable for source generation.
        /// </summary>
        private static string? TypedConstantToLiteral(TypedConstant constant)
        {
            if (constant.Kind == TypedConstantKind.Error)
                return null;

            if (constant.IsNull)
                return "null";

            if (constant.Kind == TypedConstantKind.Array)
            {
                string elementType = constant.Type is IArrayTypeSymbol arrayType
                    ? arrayType.ElementType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    : "object";
                var items = new List<string>();
                foreach (TypedConstant item in constant.Values)
                {
                    string? itemLiteral = TypedConstantToLiteral(item);
                    if (itemLiteral == null)
                        return null;
                    items.Add(itemLiteral);
                }
                return $"new {elementType}[] {{ {string.Join(", ", items)} }}";
            }

            if (constant.Kind == TypedConstantKind.Type)
            {
                // Type argument: emit typeof(...) as a string
                if (constant.Value is INamedTypeSymbol typeSymbol)
                {
                    string typeName = typeSymbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        .Replace("global::", string.Empty);
                    return $"\"{typeName}\"";
                }
                return "null";
            }

            switch (constant.Value)
            {
                case float f:
                    if (float.IsNaN(f))
                        return "float.NaN";
                    if (float.IsInfinity(f))
                        return f > 0 ? "float.PositiveInfinity" : "float.NegativeInfinity";
                    return f.ToString("R", CultureInfo.InvariantCulture) + "f";
                case double d:
                    if (double.IsNaN(d))
                        return "double.NaN";
                    if (double.IsInfinity(d))
                        return d > 0 ? "double.PositiveInfinity" : "double.NegativeInfinity";
                    return d.ToString("R", CultureInfo.InvariantCulture) + "d";
                case int i:
                    return i.ToString(CultureInfo.InvariantCulture);
                case long l:
                    return l.ToString(CultureInfo.InvariantCulture) + "L";
                case bool b:
                    return b ? "true" : "false";
                case string s:
                    return $"\"{EscapeStringLiteral(s)}\"";
                case byte by:
                    return $"(byte){by}";
                case char c:
                    return $"'{EscapeCharLiteral(c)}'";
                default:
                    return constant.Value?.ToString();
            }
        }

        /// <summary>
        /// Converts a Roslyn TypedConstant to the JSON value the descriptor manifest carries, or
        /// null when it has none. A float keeps a decimal point, so a whole number reads as the
        /// same float the Rust lowering writes, and a non-finite one is JSON null.
        /// </summary>
        private static string? TypedConstantToJson(TypedConstant constant)
        {
            if (constant.Kind == TypedConstantKind.Error)
                return null;

            if (constant.IsNull)
                return "null";

            if (constant.Kind == TypedConstantKind.Array)
            {
                var items = new List<string>();
                foreach (TypedConstant item in constant.Values)
                {
                    string? itemJson = TypedConstantToJson(item);
                    if (itemJson == null)
                        return null;
                    items.Add(itemJson);
                }
                return "[" + string.Join(",", items) + "]";
            }

            if (constant.Kind == TypedConstantKind.Type)
            {
                if (constant.Value is INamedTypeSymbol typeSymbol)
                {
                    return JsonString(typeSymbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        .Replace("global::", string.Empty));
                }
                return "null";
            }

            switch (constant.Value)
            {
                case float f:
                    return float.IsNaN(f) || float.IsInfinity(f)
                        ? "null"
                        : FloatJson(f.ToString("R", CultureInfo.InvariantCulture));
                case double d:
                    return double.IsNaN(d) || double.IsInfinity(d)
                        ? "null"
                        : FloatJson(d.ToString("R", CultureInfo.InvariantCulture));
                case bool b:
                    return b ? "true" : "false";
                case string s:
                    return JsonString(s);
                case char c:
                    return JsonString(c.ToString());
                case IFormattable number:
                    return number.ToString(null, CultureInfo.InvariantCulture);
                default:
                    return null;
            }
        }

        private static string FloatJson(string roundTrip)
        {
            return roundTrip.IndexOfAny(new[] { '.', 'E', 'e' }) >= 0 ? roundTrip : roundTrip + ".0";
        }

        private static string EscapeStringLiteral(string s)
        {
            return s.Replace("\\", "\\\\").Replace("\"", "\\\"").Replace("\n", "\\n").Replace("\r", "\\r").Replace("\t", "\\t");
        }

        private static string EscapeCharLiteral(char c)
        {
            switch (c)
            {
                case '\\': return "\\\\";
                case '\'': return "\\'";
                case '\n': return "\\n";
                case '\r': return "\\r";
                case '\t': return "\\t";
                default: return c.ToString();
            }
        }

    }
}
