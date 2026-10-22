using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static readonly DiagnosticDescriptor InvalidWindowStateRule = new DiagnosticDescriptor(
            "ACACIA702", "Unsupported editor window state", "{0}", "Acacia.Editor",
            DiagnosticSeverity.Error, true);

        private sealed class WindowValueModel
        {
            public WindowValueModel(ITypeSymbol type, string kind, int index)
            { Type = type; Kind = kind; Index = index; }
            public ITypeSymbol Type { get; }
            public string Code => Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            public string Kind { get; }
            public int Index { get; }
            public string? Category { get; set; }
            public List<WindowValueModel> Arguments { get; } = new List<WindowValueModel>();
            public List<WindowFieldModel> Fields { get; } = new List<WindowFieldModel>();
        }

        private sealed class WindowFieldModel
        {
            public WindowFieldModel(IFieldSymbol field, WindowValueModel value, int index)
            { Field = field; Value = value; Index = index; }
            public IFieldSymbol Field { get; }
            public WindowValueModel Value { get; }
            public int Index { get; }
            public string Key => Field.ContainingAssembly.Identity.Name + ":" +
                MetadataFullName(Field.ContainingType) + ":" + Field.Name;
            public string Schema => WindowTypeSchema(Field.Type);
        }

        private static string WindowTypeSchema(ITypeSymbol type)
        {
            if (type is IArrayTypeSymbol array)
                return WindowTypeSchema(array.ElementType) + "[" + new string(',', array.Rank - 1) + "]";
            if (type is INamedTypeSymbol named && named.IsGenericType)
                return named.ContainingAssembly.Identity.Name + ":" + MetadataFullName(named.OriginalDefinition) +
                    "<" + string.Join(",", named.TypeArguments.Select(WindowTypeSchema)) + ">";
            return type.ContainingAssembly?.Identity.Name + ":" + type.ToDisplayString(ClrTypeFormat);
        }

        private sealed class WindowCodecModel
        {
            public List<WindowValueModel> Values { get; } = new List<WindowValueModel>();
            public List<WindowFieldModel> Fields { get; } = new List<WindowFieldModel>();
            public List<WindowFieldModel> Accessors { get; } = new List<WindowFieldModel>();
        }

        private sealed class WindowCodecError : Exception
        {
            public WindowCodecError(ISymbol symbol, string message) : base(message) { Symbol = symbol; }
            public ISymbol Symbol { get; }
        }

        private static IEnumerable<IFieldSymbol> WindowStateFields(INamedTypeSymbol type, INamedTypeSymbol? stop)
        {
            for (INamedTypeSymbol? current = type; current is not null &&
                 current.SpecialType != SpecialType.System_Object &&
                 !SymbolEqualityComparer.Default.Equals(current, stop); current = current.BaseType)
            {
                foreach (IFieldSymbol field in current.GetMembers().OfType<IFieldSymbol>().OrderBy(f => f.Name, StringComparer.Ordinal))
                {
                    bool explicitField = HasAttribute(field, "SerializeFieldAttribute");
                    if (HasAttribute(field, "NonSerializedAttribute")) continue;
                    if (field.IsImplicitlyDeclared)
                    {
                        if (explicitField) throw new WindowCodecError(field,
                            $"Window state '{field}' is an implicit backing field; apply [SerializeField] to a declared field.");
                        continue;
                    }
                    if (explicitField && (field.IsStatic || field.IsConst || field.IsReadOnly))
                        throw new WindowCodecError(field, $"Window state field '{field}' must not be static, const or readonly.");
                    if (!field.IsStatic && !field.IsConst && !field.IsReadOnly &&
                        (explicitField || field.DeclaredAccessibility == Accessibility.Public))
                        yield return field;
                }
            }
        }

        private static WindowCodecModel BuildWindowCodec(Compilation compilation, INamedTypeSymbol type, INamedTypeSymbol windowBase)
        {
            var result = new WindowCodecModel();
            var values = new Dictionary<ITypeSymbol, WindowValueModel>(SymbolEqualityComparer.Default);
            WindowValueModel Value(ITypeSymbol symbol)
            {
                if (values.TryGetValue(symbol, out WindowValueModel? existing)) return existing;
                string full = symbol.ToDisplayString(ClrTypeFormat).Replace("global::", string.Empty);
                string? category = null;
                if (!SerializablePrimitiveCategories.TryGetValue(full, out category) &&
                    !SerializableMathCategories.TryGetValue(full, out category))
                    SerializableEngineCategories.TryGetValue(full, out category);
                string kind;
                if (category != null || symbol.TypeKind == TypeKind.Enum) kind = "scalar";
                else if (full == "System.Guid" || full == "System.Decimal" || full == "System.DateTime" ||
                         full == "System.DateTimeOffset" || full == "System.TimeSpan") kind = full;
                else if (symbol is IArrayTypeSymbol array && array.Rank == 1) kind = "array";
                else if (symbol is INamedTypeSymbol named && named.IsGenericType &&
                    named.ContainingNamespace.ToDisplayString() == "System.Collections.Generic" &&
                    (named.Name == "List" || named.Name == "Dictionary" || named.Name == "HashSet")) kind = named.Name;
                else if (symbol is INamedTypeSymbol nullable && nullable.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T) kind = "nullable";
                else if (TryGetAssetRefType(symbol, out _, out _)) { kind = "scalar"; category = "assetRef"; }
                else if (symbol is INamedTypeSymbol aggregate && HasSerializableAttribute(aggregate)) kind = "aggregate";
                else throw new WindowCodecError(symbol, $"Window state type '{full}' is unsupported; use scalar values, one-dimensional arrays, List, Dictionary, HashSet or concrete [Serializable] graphs.");

                if (!compilation.IsSymbolAccessibleWithin(symbol, compilation.Assembly))
                    throw new WindowCodecError(symbol, $"Window state type '{full}' must be accessible to generated code.");
                var value = new WindowValueModel(symbol, kind, result.Values.Count) { Category = category ?? (symbol.TypeKind == TypeKind.Enum ? "enum" : null) };
                values.Add(symbol, value);
                result.Values.Add(value);
                if (kind == "array") value.Arguments.Add(Value(((IArrayTypeSymbol)symbol).ElementType));
                else if (kind == "List" || kind == "Dictionary" || kind == "HashSet" || kind == "nullable")
                {
                    foreach (ITypeSymbol argument in ((INamedTypeSymbol)symbol).TypeArguments) value.Arguments.Add(Value(argument));
                    if ((kind == "Dictionary" || kind == "HashSet") &&
                        value.Arguments[0].Kind != "scalar" && value.Arguments[0].Kind != "System.Guid")
                        throw new WindowCodecError(symbol, $"Window state {kind} keys/elements must be scalars, enums, strings or Guid.");
                }
                else if (kind == "aggregate")
                {
                    var aggregate = (INamedTypeSymbol)symbol;
                    if (IsInGenericType(aggregate) || aggregate.IsGenericType || aggregate.IsAbstract ||
                        (aggregate.IsReferenceType && !aggregate.IsSealed))
                        throw new WindowCodecError(symbol, $"Window state graph type '{full}' must be nongeneric and concrete; reference graph types must be sealed (polymorphism is unsupported).");
                    if (aggregate.IsReferenceType && !aggregate.InstanceConstructors.Any(c => c.Parameters.Length == 0))
                        throw new WindowCodecError(symbol, $"Window state graph type '{full}' needs a parameterless constructor.");
                    foreach (IFieldSymbol field in WindowStateFields(aggregate, null)) value.Fields.Add(Field(field));
                }
                return value;
            }
            WindowFieldModel Field(IFieldSymbol field)
            {
                if (field.ContainingType.IsGenericType || !compilation.IsSymbolAccessibleWithin(field.ContainingType, compilation.Assembly))
                    throw new WindowCodecError(field, $"Window state field '{field}' needs an accessible nongeneric declaring type.");
                var resultField = new WindowFieldModel(field, Value(field.Type), result.Accessors.Count);
                result.Accessors.Add(resultField);
                return resultField;
            }
            var fields = WindowStateFields(type, windowBase).ToArray();
            if (fields.Length != 0)
            {
                if (IsInGenericType(type)) throw new WindowCodecError(type, $"Window state type '{type}' must be nongeneric.");
                if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                    throw new WindowCodecError(type, $"Window state type '{type}' must be accessible to generated code.");
                if (!type.InstanceConstructors.Any(c => c.Parameters.Length == 0 && compilation.IsSymbolAccessibleWithin(c, compilation.Assembly)))
                    throw new WindowCodecError(type, $"Window state type '{type}' needs an accessible parameterless constructor.");
            }
            foreach (IFieldSymbol field in fields) result.Fields.Add(Field(field));
            return result;
        }
    }
}
