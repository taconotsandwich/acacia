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
    public sealed partial class PersistenceGenerator : IIncrementalGenerator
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
            sb.AppendLine("        internal static void Initialize()");
            sb.AppendLine("        {");
            sb.AppendLine("            if (!global::Acacia.Engine.ScriptRuntime.IsInEditorPluginContext)");
            sb.AppendLine("                Register();");
            sb.AppendLine("        }");
            sb.AppendLine();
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
            sb.AppendLine($"{indent}    \"{GeneratorStrings.EscapeQuotes(model.FullyQualifiedName)}\",");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.EscapeQuotes(GeneratorNaming.SimpleName(model.FullyQualifiedName))}\",");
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
            sb.AppendLine($"{indent}    \"{GeneratorStrings.EscapeQuotes(name)}\",");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.EscapeQuotes(storageName)}\",");
            sb.AppendLine($"{indent}    PersistenceFieldKind.{FieldKindName(type.Kind)},");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.EscapeQuotes(type.DisplayTypeName)}\",");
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
                sb.AppendLine($"{indent}    new string[] {{ {string.Join(", ", type.EnumMembers.Select(static member => "\"" + GeneratorStrings.EscapeQuotes(member) + "\""))} }}");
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
                sb.AppendLine($"                    throw new MissingMemberException(\"{GeneratorStrings.EscapeQuotes(model.FullyQualifiedName)}\", fieldName);");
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
    }
}
