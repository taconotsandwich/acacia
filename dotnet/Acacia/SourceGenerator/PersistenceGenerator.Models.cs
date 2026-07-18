using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public sealed partial class PersistenceGenerator     {

        private static string AppendDecodeValue(
            StringBuilder sb,
            FieldTypeModel type,
            string fieldExpression,
            string prefix,
            string indent)
        {
            switch (type.Kind)
            {
                case FieldKind.Bool:
                    return $"PersistenceCodec.DecodeBool({fieldExpression})";
                case FieldKind.Int32:
                    return $"PersistenceCodec.DecodeInt32({fieldExpression})";
                case FieldKind.Int64:
                    return $"PersistenceCodec.DecodeInt64({fieldExpression})";
                case FieldKind.Float32:
                    return $"PersistenceCodec.DecodeFloat32({fieldExpression})";
                case FieldKind.Float64:
                    return $"PersistenceCodec.DecodeFloat64({fieldExpression})";
                case FieldKind.String:
                    return $"PersistenceCodec.DecodeString({fieldExpression})";
                case FieldKind.Enum:
                    return $"DecodeEnum_{type.EnumHelperName}(PersistenceCodec.DecodeEnum({fieldExpression}))";
                case FieldKind.Object:
                    return $"Decode_{type.HelperName}(PersistenceCodec.DecodeObject({fieldExpression}))";
                case FieldKind.Array:
                    sb.AppendLine($"{indent}var {prefix}_items = PersistenceCodec.DecodeArray({fieldExpression});");
                    sb.AppendLine($"{indent}var {prefix}_array = new {type.Element!.CodeQualifiedName}[{prefix}_items.Count];");
                    sb.AppendLine($"{indent}for (int {prefix}_i = 0; {prefix}_i < {prefix}_items.Count; {prefix}_i++)");
                    sb.AppendLine($"{indent}{{");
                    string arrayDecoded = AppendDecodeValue(sb, type.Element, $"{prefix}_items[{prefix}_i]", prefix + "_item", indent + "    ");
                    sb.AppendLine($"{indent}    {prefix}_array[{prefix}_i] = {arrayDecoded};");
                    sb.AppendLine($"{indent}}}");
                    return $"{prefix}_array";
                case FieldKind.List:
                    sb.AppendLine($"{indent}var {prefix}_items = PersistenceCodec.DecodeArray({fieldExpression});");
                    sb.AppendLine($"{indent}var {prefix}_list = new List<{type.Element!.CodeQualifiedName}>({prefix}_items.Count);");
                    sb.AppendLine($"{indent}for (int {prefix}_i = 0; {prefix}_i < {prefix}_items.Count; {prefix}_i++)");
                    sb.AppendLine($"{indent}{{");
                    string listDecoded = AppendDecodeValue(sb, type.Element, $"{prefix}_items[{prefix}_i]", prefix + "_item", indent + "    ");
                    sb.AppendLine($"{indent}    {prefix}_list.Add({listDecoded});");
                    sb.AppendLine($"{indent}}}");
                    return $"{prefix}_list";
                default:
                    throw new InvalidOperationException();
            }
        }

        private static string EscapeString(string value)
        {
            return value.Replace("\\", "\\\\").Replace("\"", "\\\"");
        }

        private static string SimpleName(string fullyQualifiedName)
        {
            int index = fullyQualifiedName.LastIndexOf('.');
            return index < 0 ? fullyQualifiedName : fullyQualifiedName.Substring(index + 1);
        }

        private static string ToSnakeCase(string name)
        {
            if (string.IsNullOrEmpty(name))
                return name;

            StringBuilder builder = new StringBuilder(name.Length + 4);
            for (int i = 0; i < name.Length; i++)
            {
                char ch = name[i];
                if (char.IsUpper(ch))
                {
                    if (i > 0)
                        builder.Append('_');
                    builder.Append(char.ToLowerInvariant(ch));
                }
                else
                {
                    builder.Append(ch);
                }
            }
            return builder.ToString();
        }

        private static uint Fnv1a32(string value)
        {
            uint hash = 2166136261u;
            foreach (byte b in Encoding.UTF8.GetBytes(value))
            {
                hash ^= b;
                hash *= 16777619u;
            }
            return hash == 0 ? 1u : hash;
        }

        private sealed class ModelBuilder
        {
            private readonly SourceProductionContext _context;
            private readonly Dictionary<string, TypeModel> _models = new Dictionary<string, TypeModel>(StringComparer.Ordinal);
            private readonly HashSet<string> _rootOptions = new HashSet<string>(StringComparer.Ordinal);
            private readonly HashSet<string> _rootSaves = new HashSet<string>(StringComparer.Ordinal);
            private readonly Dictionary<string, string> _enumHelpers = new Dictionary<string, string>(StringComparer.Ordinal);

            public ModelBuilder(SourceProductionContext context)
            {
                _context = context;
            }

            public bool HasErrors { get; private set; }

            public List<TypeModel> Models
            {
                get
                {
                    foreach (TypeModel model in _models.Values)
                    {
                        model.IsRootOptions = _rootOptions.Contains(model.CodeQualifiedName);
                        model.IsRootSave = _rootSaves.Contains(model.CodeQualifiedName);
                    }
                    return _models.Values.OrderBy(static m => m.HelperName, StringComparer.Ordinal).ToList();
                }
            }

            public void AddRoot(PersistenceRoot root)
            {
                string codeName = root.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                if (root.IsOptions)
                    _rootOptions.Add(codeName);
                else
                    _rootSaves.Add(codeName);

                BuildType(root.Type);
            }

            private TypeModel? BuildType(INamedTypeSymbol symbol)
            {
                string codeName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                if (_models.TryGetValue(codeName, out TypeModel existing))
                    return existing;

                if (!IsAccessible(symbol))
                {
                    Report(Diagnostic.Create(
                        InaccessibleTypeRule,
                        symbol.Locations.FirstOrDefault(),
                        symbol.ToDisplayString()));
                    return null;
                }

                string fullyQualifiedName = codeName.Replace("global::", string.Empty);
                TypeModel model = new TypeModel(
                    fullyQualifiedName,
                    codeName,
                    "Type" + _models.Count,
                    Fnv1a32(fullyQualifiedName));
                _models.Add(codeName, model);

                foreach (ISymbol member in SerializableMembers(symbol))
                {
                    ITypeSymbol memberType = MemberType(member);
                    FieldTypeModel? fieldType = BuildFieldType(memberType, member);
                    if (fieldType == null)
                        continue;

                    model.Fields.Add(new FieldModel(member.Name, ToSnakeCase(member.Name), fieldType));
                }

                return model;
            }

            private FieldTypeModel? BuildFieldType(ITypeSymbol type, ISymbol owner)
            {
                switch (type.SpecialType)
                {
                    case SpecialType.System_Boolean:
                        return FieldTypeModel.Primitive(FieldKind.Bool, type);
                    case SpecialType.System_Int32:
                        return FieldTypeModel.Primitive(FieldKind.Int32, type);
                    case SpecialType.System_Int64:
                        return FieldTypeModel.Primitive(FieldKind.Int64, type);
                    case SpecialType.System_Single:
                        return FieldTypeModel.Primitive(FieldKind.Float32, type);
                    case SpecialType.System_Double:
                        return FieldTypeModel.Primitive(FieldKind.Float64, type);
                    case SpecialType.System_String:
                        return FieldTypeModel.Primitive(FieldKind.String, type);
                }

                if (type.TypeKind == TypeKind.Enum && type is INamedTypeSymbol enumType)
                    return FieldTypeModel.Enum(enumType, EnumHelper(enumType));

                if (type is IArrayTypeSymbol arrayType)
                {
                    FieldTypeModel? element = BuildFieldType(arrayType.ElementType, owner);
                    if (element == null)
                        return null;
                    return FieldTypeModel.Container(FieldKind.Array, type, element);
                }

                if (TryGetListElement(type, out ITypeSymbol? listElement))
                {
                    FieldTypeModel? element = BuildFieldType(listElement!, owner);
                    if (element == null)
                        return null;
                    return FieldTypeModel.Container(FieldKind.List, type, element);
                }

                if (IsEnumerable(type))
                {
                    Report(Diagnostic.Create(
                        UnsupportedFieldRule,
                        owner.Locations.FirstOrDefault(),
                        owner.Name,
                        type.ToDisplayString()));
                    return null;
                }

                if (type is INamedTypeSymbol named
                    && (named.TypeKind == TypeKind.Class || named.TypeKind == TypeKind.Struct)
                    && HasParameterlessConstructor(named))
                {
                    if (!HasSystemSerializableAttribute(named))
                    {
                        Report(Diagnostic.Create(
                            SerializableNestedTypeRule,
                            owner.Locations.FirstOrDefault(),
                            owner.Name,
                            named.ToDisplayString()));
                        return null;
                    }

                    TypeModel? model = BuildType(named);
                    if (model != null)
                        return FieldTypeModel.Object(named, model.HelperName);
                }

                Report(Diagnostic.Create(
                    UnsupportedFieldRule,
                    owner.Locations.FirstOrDefault(),
                    owner.Name,
                    type.ToDisplayString()));
                return null;
            }

            private void Report(Diagnostic diagnostic)
            {
                HasErrors = true;
                _context.ReportDiagnostic(diagnostic);
            }

            private string EnumHelper(INamedTypeSymbol enumType)
            {
                string codeName = enumType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                if (_enumHelpers.TryGetValue(codeName, out string helper))
                    return helper;

                helper = "Enum" + _enumHelpers.Count;
                _enumHelpers.Add(codeName, helper);
                return helper;
            }
        }

        private static IEnumerable<ISymbol> SerializableMembers(INamedTypeSymbol symbol)
        {
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is IPropertySymbol property)
                {
                    if (property.IsStatic || property.IsIndexer)
                        continue;
                    if (property.GetMethod == null || property.SetMethod == null)
                        continue;
                    if (!IsAccessible(property))
                        continue;
                    yield return property;
                }
                else if (member is IFieldSymbol field)
                {
                    if (field.IsStatic || field.IsConst || field.IsReadOnly)
                        continue;
                    if (!IsAccessible(field))
                        continue;
                    yield return field;
                }
            }
        }

        private static ITypeSymbol MemberType(ISymbol member)
        {
            if (member is IPropertySymbol property)
                return property.Type;
            return ((IFieldSymbol)member).Type;
        }

        private static bool TryGetListElement(ITypeSymbol type, out ITypeSymbol? element)
        {
            element = null;
            if (type is not INamedTypeSymbol named || !named.IsGenericType)
                return false;

            if (named.Name == "List" &&
                named.TypeArguments.Length == 1 &&
                named.ContainingNamespace?.ToDisplayString() == "System.Collections.Generic" &&
                named.ContainingAssembly?.Name is "System.Private.CoreLib" or "System.Collections" or "mscorlib" or "netstandard")
            {
                element = named.TypeArguments[0];
                return true;
            }

            return false;
        }

        private static bool IsEnumerable(ITypeSymbol type)
        {
            return type.AllInterfaces.Any(static iface =>
            {
                if (iface.Name != "IEnumerable" ||
                    iface.ContainingNamespace?.ToDisplayString() != "System.Collections")
                {
                    return false;
                }

                string? assemblyName = iface.ContainingAssembly?.Name;
                return assemblyName is "System.Private.CoreLib" or "System.Runtime" or "mscorlib" or "netstandard";
            });
        }

        private static bool HasParameterlessConstructor(INamedTypeSymbol symbol)
        {
            if (symbol.TypeKind == TypeKind.Struct)
                return true;

            foreach (IMethodSymbol ctor in symbol.InstanceConstructors)
            {
                if (ctor.Parameters.Length == 0 && IsAccessible(ctor))
                    return true;
            }

            return false;
        }

        private static bool IsAccessible(ISymbol symbol)
        {
            return symbol.DeclaredAccessibility == Accessibility.Public
                || symbol.DeclaredAccessibility == Accessibility.Internal;
        }

        private sealed class PersistenceRoot
        {
            public PersistenceRoot(INamedTypeSymbol type, bool isOptions)
            {
                Type = type;
                IsOptions = isOptions;
            }

            public INamedTypeSymbol Type { get; }
            public bool IsOptions { get; }
        }

        private sealed class TypeModel
        {
            public TypeModel(string fullyQualifiedName, string codeQualifiedName, string helperName, uint typeId)
            {
                FullyQualifiedName = fullyQualifiedName;
                CodeQualifiedName = codeQualifiedName;
                HelperName = helperName;
                TypeId = typeId;
            }

            public string FullyQualifiedName { get; }
            public string CodeQualifiedName { get; }
            public string HelperName { get; }
            public uint TypeId { get; }
            public bool IsRootOptions { get; set; }
            public bool IsRootSave { get; set; }
            public List<FieldModel> Fields { get; } = new List<FieldModel>();
        }

        private sealed class FieldModel
        {
            public FieldModel(string name, string storageName, FieldTypeModel type)
            {
                Name = name;
                StorageName = storageName;
                Type = type;
            }

            public string Name { get; }
            public string StorageName { get; }
            public FieldTypeModel Type { get; }
        }

        private sealed class FieldTypeModel
        {
            private FieldTypeModel(FieldKind kind, ITypeSymbol symbol)
            {
                Kind = kind;
                CodeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                DisplayTypeName = CodeQualifiedName.Replace("global::", string.Empty);
            }

            public FieldKind Kind { get; }
            public string CodeQualifiedName { get; }
            public string DisplayTypeName { get; }
            public FieldTypeModel? Element { get; private set; }
            public string? HelperName { get; private set; }
            public string? EnumHelperName { get; private set; }
            public List<string> EnumMembers { get; } = new List<string>();

            public static FieldTypeModel Primitive(FieldKind kind, ITypeSymbol symbol)
            {
                return new FieldTypeModel(kind, symbol);
            }

            public static FieldTypeModel Enum(INamedTypeSymbol symbol, string helperName)
            {
                FieldTypeModel model = new FieldTypeModel(FieldKind.Enum, symbol)
                {
                    EnumHelperName = helperName,
                };
                foreach (ISymbol member in symbol.GetMembers())
                {
                    if (member is IFieldSymbol { IsStatic: true, HasConstantValue: true } field)
                        model.EnumMembers.Add(field.Name);
                }
                return model;
            }

            public static FieldTypeModel Object(INamedTypeSymbol symbol, string helperName)
            {
                return new FieldTypeModel(FieldKind.Object, symbol)
                {
                    HelperName = helperName,
                };
            }

            public static FieldTypeModel Container(FieldKind kind, ITypeSymbol symbol, FieldTypeModel element)
            {
                return new FieldTypeModel(kind, symbol)
                {
                    Element = element,
                };
            }
        }

        private enum FieldKind
        {
            Bool,
            Int32,
            Int64,
            Float32,
            Float64,
            String,
            Enum,
            Object,
            Array,
            List,
        }
    }
}
