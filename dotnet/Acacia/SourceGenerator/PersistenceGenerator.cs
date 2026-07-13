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
    [Generator]
    public sealed class PersistenceGenerator : IIncrementalGenerator
    {
        private const string EngineAssemblyName = "Acacia.Engine";
        private const string PersistenceNamespace = "Acacia.Engine.Persistence";

        private static readonly DiagnosticDescriptor UnsupportedFieldRule =
            new DiagnosticDescriptor(
                "ACAPERSIST001",
                "Unsupported persistence field",
                "Persistence field '{0}' uses unsupported type '{1}'",
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor InaccessibleTypeRule =
            new DiagnosticDescriptor(
                "ACAPERSIST002",
                "Inaccessible persistence type",
                "Persistence type '{0}' must be public or internal so generated codecs can access it",
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor SerializableNestedTypeRule =
            new DiagnosticDescriptor(
                "ACAPERSIST003",
                "Nested persistence type requires SerializableAttribute",
                "Nested persistence field '{0}' uses type '{1}', which must be marked [Serializable]",
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<PersistenceRoot?> optionsProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetOptionsRoot(ctx))
                .Where(static root => root != null);

            IncrementalValuesProvider<PersistenceRoot?> saveProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is InvocationExpressionSyntax,
                    transform: static (ctx, _) => GetSaveRoot(ctx))
                .Where(static root => root != null);

            IncrementalValueProvider<(
                ImmutableArray<PersistenceRoot?> Options,
                ImmutableArray<PersistenceRoot?> Saves)> roots =
                optionsProvider.Collect().Combine(saveProvider.Collect());

            context.RegisterSourceOutput(roots, static (spc, source) =>
            {
                var builder = new ModelBuilder(spc);
                foreach (PersistenceRoot? root in source.Options)
                {
                    if (root != null)
                        builder.AddRoot(root);
                }
                foreach (PersistenceRoot? root in source.Saves)
                {
                    if (root != null)
                        builder.AddRoot(root);
                }

                if (builder.HasErrors)
                    return;

                List<TypeModel> models = builder.Models;
                if (models.Count == 0)
                    return;

                spc.AddSource(
                    "PersistenceRegistration.g.cs",
                    SourceText.From(BuildRegistration(models), Encoding.UTF8));
            });
        }

        private static PersistenceRoot? GetOptionsRoot(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
                return null;
            if (!HasExactEngineAttribute(symbol, "OptionsAttribute"))
                return null;
            return new PersistenceRoot(symbol, isOptions: true);
        }

        private static PersistenceRoot? GetSaveRoot(GeneratorSyntaxContext ctx)
        {
            InvocationExpressionSyntax invocation = (InvocationExpressionSyntax)ctx.Node;
            if (ctx.SemanticModel.GetSymbolInfo(invocation).Symbol is not IMethodSymbol method)
                return null;
            if (!IsExactEnginePersistenceType(method.ContainingType, "SaveSystem"))
                return null;
            if (!IsSaveCodecMethod(method.Name))
                return null;
            if (method.TypeArguments.Length != 1)
                return null;
            if (method.TypeArguments[0] is not INamedTypeSymbol type)
                return null;
            if (type.TypeKind != TypeKind.Class)
                return null;

            return new PersistenceRoot(type, isOptions: false);
        }

        private static bool IsSaveCodecMethod(string name)
        {
            return name == "Register"
                || name == "Write"
                || name == "Read"
                || name == "ReadOrDefault"
                || name == "WriteAsync"
                || name == "ReadAsync"
                || name == "ReadOrDefaultAsync"
                || name == "ConfigureAutoSave";
        }

        private static bool HasExactEngineAttribute(ISymbol symbol, string name)
        {
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (IsExactEnginePersistenceType(attr.AttributeClass, name))
                    return true;
            }

            return false;
        }

        private static bool IsExactEnginePersistenceType(INamedTypeSymbol? symbol, string name)
        {
            return symbol != null &&
                symbol.Name == name &&
                symbol.ContainingNamespace?.ToDisplayString() == PersistenceNamespace &&
                symbol.ContainingAssembly?.Name == EngineAssemblyName;
        }

        private static bool HasSystemSerializableAttribute(ISymbol symbol)
        {
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                INamedTypeSymbol? attributeType = attr.AttributeClass;
                if (attributeType == null ||
                    attributeType.Name != "SerializableAttribute" ||
                    attributeType.ContainingNamespace?.ToDisplayString() != "System")
                {
                    continue;
                }

                string? assemblyName = attributeType.ContainingAssembly?.Name;
                if (assemblyName is "System.Private.CoreLib" or "System.Runtime" or "mscorlib" or "netstandard")
                    return true;
            }

            return false;
        }

        private static string BuildRegistration(List<TypeModel> models)
        {
            StringBuilder sb = new StringBuilder();
            Dictionary<string, TypeModel> modelsByHelper =
                models.ToDictionary(static model => model.HelperName, StringComparer.Ordinal);
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.Collections.Generic;");
            sb.AppendLine("using System.IO;");
            sb.AppendLine("using System.Runtime.CompilerServices;");
            sb.AppendLine("using Acacia.Engine.Persistence;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class PersistenceRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        [ModuleInitializer]");
            sb.AppendLine("        internal static void Register()");
            sb.AppendLine("        {");

            foreach (TypeModel model in models.Where(static m => m.IsRootOptions))
            {
                sb.AppendLine($"            PersistenceRegistry.RegisterOptions<{model.CodeQualifiedName}>(");
                sb.AppendLine($"                0x{model.TypeId:X8}U,");
                AppendTypeSchema(sb, model, modelsByHelper, $"0x{model.TypeId:X8}U", "                ");
                sb.AppendLine(",");
                sb.AppendLine($"                static value => Encode_{model.HelperName}(value),");
                sb.AppendLine($"                static bytes => Decode_{model.HelperName}(bytes),");
                sb.AppendLine($"                static (target, fieldName) => Reset_{model.HelperName}(target, fieldName));");
            }

            foreach (TypeModel model in models.Where(static m => m.IsRootSave && !m.IsRootOptions))
            {
                sb.AppendLine($"            PersistenceRegistry.RegisterSave<{model.CodeQualifiedName}>(");
                AppendTypeSchema(sb, model, modelsByHelper, "null", "                ");
                sb.AppendLine(",");
                sb.AppendLine($"                static value => Encode_{model.HelperName}(value),");
                sb.AppendLine($"                static bytes => Decode_{model.HelperName}(bytes));");
            }

            sb.AppendLine("        }");
            sb.AppendLine();

            foreach (FieldTypeModel enumType in CollectEnumTypes(models))
            {
                EmitEnumCodec(sb, enumType);
            }

            foreach (TypeModel model in models)
            {
                EmitCodec(sb, model);
            }

            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static void AppendTypeSchema(
            StringBuilder sb,
            TypeModel model,
            Dictionary<string, TypeModel> modelsByHelper,
            string optionsTypeId,
            string indent)
        {
            sb.AppendLine($"{indent}new PersistenceTypeSchema(");
            sb.AppendLine($"{indent}    \"{EscapeString(model.FullyQualifiedName)}\",");
            sb.AppendLine($"{indent}    \"{EscapeString(SimpleName(model.FullyQualifiedName))}\",");
            sb.AppendLine($"{indent}    {optionsTypeId},");
            AppendFieldArray(sb, model.Fields, modelsByHelper, indent + "    ");
            sb.Append($"{indent})");
        }

        private static void AppendFieldArray(
            StringBuilder sb,
            IReadOnlyList<FieldModel> fields,
            Dictionary<string, TypeModel> modelsByHelper,
            string indent)
        {
            sb.AppendLine($"{indent}new PersistenceFieldSchema[]");
            sb.AppendLine($"{indent}{{");
            foreach (FieldModel field in fields)
            {
                AppendFieldSchema(sb, field.Name, field.StorageName, field.Type, modelsByHelper, indent + "    ");
                sb.AppendLine(",");
            }
            sb.AppendLine($"{indent}}}");
        }

        private static void AppendFieldSchema(
            StringBuilder sb,
            string name,
            string storageName,
            FieldTypeModel type,
            Dictionary<string, TypeModel> modelsByHelper,
            string indent)
        {
            sb.AppendLine($"{indent}new PersistenceFieldSchema(");
            sb.AppendLine($"{indent}    \"{EscapeString(name)}\",");
            sb.AppendLine($"{indent}    \"{EscapeString(storageName)}\",");
            sb.AppendLine($"{indent}    PersistenceFieldKind.{FieldKindName(type.Kind)},");
            sb.AppendLine($"{indent}    \"{EscapeString(type.DisplayTypeName)}\",");
            if (type.Element is null)
            {
                sb.AppendLine($"{indent}    null,");
            }
            else
            {
                AppendFieldSchema(sb, "[]", "[]", type.Element, modelsByHelper, indent + "    ");
                sb.AppendLine(",");
            }

            if (type.Kind == FieldKind.Object
                && type.HelperName != null
                && modelsByHelper.TryGetValue(type.HelperName, out TypeModel? childModel))
            {
                AppendFieldArray(sb, childModel.Fields, modelsByHelper, indent + "    ");
                sb.AppendLine(",");
            }
            else
            {
                sb.AppendLine($"{indent}    Array.Empty<PersistenceFieldSchema>(),");
            }

            if (type.Kind == FieldKind.Enum)
            {
                sb.AppendLine($"{indent}    new string[] {{ {string.Join(", ", type.EnumMembers.Select(static member => "\"" + EscapeString(member) + "\""))} }}");
            }
            else
            {
                sb.AppendLine($"{indent}    Array.Empty<string>()");
            }
            sb.Append($"{indent})");
        }

        private static string FieldKindName(FieldKind kind)
        {
            return kind.ToString();
        }

        private static List<FieldTypeModel> CollectEnumTypes(List<TypeModel> models)
        {
            var byHelper = new Dictionary<string, FieldTypeModel>(StringComparer.Ordinal);
            foreach (TypeModel model in models)
            {
                foreach (FieldModel field in model.Fields)
                    CollectEnumTypes(field.Type, byHelper);
            }
            return byHelper.Values.OrderBy(static type => type.EnumHelperName, StringComparer.Ordinal).ToList();
        }

        private static void CollectEnumTypes(
            FieldTypeModel type,
            Dictionary<string, FieldTypeModel> byHelper)
        {
            if (type.Kind == FieldKind.Enum && type.EnumHelperName != null)
                byHelper[type.EnumHelperName] = type;
            if (type.Element != null)
                CollectEnumTypes(type.Element, byHelper);
        }

        private static void EmitEnumCodec(StringBuilder sb, FieldTypeModel enumType)
        {
            sb.AppendLine($"        private static string EncodeEnum_{enumType.EnumHelperName}({enumType.CodeQualifiedName} value)");
            sb.AppendLine("        {");
            sb.AppendLine("            switch (value)");
            sb.AppendLine("            {");
            foreach (string member in enumType.EnumMembers)
                sb.AppendLine($"                case {enumType.CodeQualifiedName}.{member}: return \"{member}\";");
            sb.AppendLine("                default: throw new InvalidDataException(\"Unknown enum value for persistence field.\");");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();

            sb.AppendLine($"        private static {enumType.CodeQualifiedName} DecodeEnum_{enumType.EnumHelperName}(string value)");
            sb.AppendLine("        {");
            sb.AppendLine("            switch (value)");
            sb.AppendLine("            {");
            foreach (string member in enumType.EnumMembers)
                sb.AppendLine($"                case \"{member}\": return {enumType.CodeQualifiedName}.{member};");
            sb.AppendLine("                default: throw new InvalidDataException(\"Unknown enum name in persistence field.\");");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        private static void EmitCodec(StringBuilder sb, TypeModel model)
        {
            sb.AppendLine($"        private static byte[] Encode_{model.HelperName}({model.CodeQualifiedName} value)");
            sb.AppendLine("        {");
            sb.AppendLine("            var fields = new Dictionary<string, PersistenceCodec.FieldPayload>(StringComparer.Ordinal);");
            for (int i = 0; i < model.Fields.Count; i++)
            {
                FieldModel field = model.Fields[i];
                AppendEncodeField(sb, field.Type, $"value.{field.Name}", $"fields[\"{field.StorageName}\"]", $"__p{i}", "            ");
            }
            sb.AppendLine("            return PersistenceCodec.EncodeFieldMap(fields);");
            sb.AppendLine("        }");
            sb.AppendLine();

            sb.AppendLine($"        private static {model.CodeQualifiedName} Decode_{model.HelperName}(ReadOnlySpan<byte> bytes)");
            sb.AppendLine("        {");
            sb.AppendLine("            var fields = PersistenceCodec.DecodeFieldMap(bytes);");
            sb.AppendLine($"            var value = new {model.CodeQualifiedName}();");
            for (int i = 0; i < model.Fields.Count; i++)
            {
                FieldModel field = model.Fields[i];
                sb.AppendLine($"            if (fields.TryGetValue(\"{field.StorageName}\", out var __field{i}))");
                sb.AppendLine("            {");
                string decoded = AppendDecodeValue(sb, field.Type, $"__field{i}", $"__p{i}", "                ");
                sb.AppendLine($"                value.{field.Name} = {decoded};");
                sb.AppendLine("            }");
            }
            sb.AppendLine("            return value;");
            sb.AppendLine("        }");
            sb.AppendLine();

            if (model.IsRootOptions)
            {
                sb.AppendLine($"        private static void Reset_{model.HelperName}({model.CodeQualifiedName} target, string fieldName)");
                sb.AppendLine("        {");
                sb.AppendLine($"            var defaults = new {model.CodeQualifiedName}();");
                sb.AppendLine("            switch (fieldName)");
                sb.AppendLine("            {");
                foreach (FieldModel field in model.Fields)
                {
                    sb.AppendLine($"                case \"{field.Name}\":");
                    sb.AppendLine($"                    target.{field.Name} = defaults.{field.Name};");
                    sb.AppendLine("                    return;");
                }
                sb.AppendLine("                default:");
                sb.AppendLine($"                    throw new MissingMemberException(\"{EscapeString(model.FullyQualifiedName)}\", fieldName);");
                sb.AppendLine("            }");
                sb.AppendLine("        }");
                sb.AppendLine();
            }
        }

        private static void AppendEncodeField(
            StringBuilder sb,
            FieldTypeModel type,
            string valueExpression,
            string targetExpression,
            string prefix,
            string indent)
        {
            switch (type.Kind)
            {
                case FieldKind.Bool:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeBool({valueExpression});");
                    break;
                case FieldKind.Int32:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeInt32({valueExpression});");
                    break;
                case FieldKind.Int64:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeInt64({valueExpression});");
                    break;
                case FieldKind.Float32:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeFloat32({valueExpression});");
                    break;
                case FieldKind.Float64:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeFloat64({valueExpression});");
                    break;
                case FieldKind.String:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeString({valueExpression});");
                    break;
                case FieldKind.Enum:
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeEnum(EncodeEnum_{type.EnumHelperName}({valueExpression}));");
                    break;
                case FieldKind.Object:
                    sb.AppendLine($"{indent}if ({valueExpression} is null) throw new InvalidOperationException(\"Persistence object field cannot be null.\");");
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeObject(Encode_{type.HelperName}({valueExpression}));");
                    break;
                case FieldKind.Array:
                    sb.AppendLine($"{indent}if ({valueExpression} is null) throw new InvalidOperationException(\"Persistence array field cannot be null.\");");
                    sb.AppendLine($"{indent}var {prefix}_items = new List<PersistenceCodec.FieldPayload>({valueExpression}.Length);");
                    sb.AppendLine($"{indent}for (int {prefix}_i = 0; {prefix}_i < {valueExpression}.Length; {prefix}_i++)");
                    sb.AppendLine($"{indent}{{");
                    AppendEncodeArrayItem(sb, type.Element!, $"{valueExpression}[{prefix}_i]", $"{prefix}_items", prefix + "_item", indent + "    ");
                    sb.AppendLine($"{indent}}}");
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeArray({prefix}_items);");
                    break;
                case FieldKind.List:
                    sb.AppendLine($"{indent}if ({valueExpression} is null) throw new InvalidOperationException(\"Persistence list field cannot be null.\");");
                    sb.AppendLine($"{indent}var {prefix}_items = new List<PersistenceCodec.FieldPayload>({valueExpression}.Count);");
                    sb.AppendLine($"{indent}for (int {prefix}_i = 0; {prefix}_i < {valueExpression}.Count; {prefix}_i++)");
                    sb.AppendLine($"{indent}{{");
                    AppendEncodeArrayItem(sb, type.Element!, $"{valueExpression}[{prefix}_i]", $"{prefix}_items", prefix + "_item", indent + "    ");
                    sb.AppendLine($"{indent}}}");
                    sb.AppendLine($"{indent}{targetExpression} = PersistenceCodec.EncodeArray({prefix}_items);");
                    break;
            }
        }

        private static void AppendEncodeArrayItem(
            StringBuilder sb,
            FieldTypeModel type,
            string valueExpression,
            string listExpression,
            string prefix,
            string indent)
        {
            string temp = prefix + "_payload";
            sb.AppendLine($"{indent}PersistenceCodec.FieldPayload {temp};");
            AppendEncodeField(sb, type, valueExpression, temp, prefix, indent);
            sb.AppendLine($"{indent}{listExpression}.Add({temp});");
        }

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
