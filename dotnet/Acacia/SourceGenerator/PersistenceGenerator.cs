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
    // Registers save types (the type argument of a SaveSystem call) and options types ([Options])
    // with PersistenceRegistry: their schema and, for options, their id. The tree codec generator
    // writes and reads their fields; this generator reports a root that has no tree codec.
    [Generator]
    public sealed partial class PersistenceGenerator : IIncrementalGenerator
    {
        private const string PersistenceNamespace = "Acacia.Engine.Persistence";

        private const string TypeMessage = "Persistence type '{0}' cannot be stored: {1}";

        private static readonly DiagnosticDescriptor UnsupportedTypeRule =
            new DiagnosticDescriptor(
                "ACAPERSIST001",
                "Unsupported persistence type or field",
                TypeMessage,
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor InaccessibleTypeRule =
            new DiagnosticDescriptor(
                "ACAPERSIST002",
                "Inaccessible persistence type",
                TypeMessage,
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor SerializableTypeRule =
            new DiagnosticDescriptor(
                "ACAPERSIST003",
                "Persistence type requires SerializableAttribute",
                TypeMessage,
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

            context.RegisterSourceOutput(roots.Combine(context.CompilationProvider), static (spc, input) =>
            {
                Compilation compilation = input.Right;
                List<PersistenceRoot> found = MergeRoots(input.Left.Options.Concat(input.Left.Saves));
                if (found.Count == 0)
                    return;

                var checker = new RootChecker(compilation);
                bool failed = false;
                foreach (PersistenceRoot root in found)
                {
                    Diagnostic? diagnostic = checker.Check(root.Type);
                    if (diagnostic == null)
                        continue;
                    spc.ReportDiagnostic(diagnostic);
                    failed = true;
                }
                if (failed)
                    return;

                spc.AddSource(
                    "PersistenceRegistration.g.cs",
                    SourceText.From(BuildRegistration(found, compilation), Encoding.UTF8));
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
            if (!GeneratorTypes.IsEngineType(method.ContainingType, PersistenceNamespace, "SaveSystem"))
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
                if (GeneratorTypes.IsEngineType(attr.AttributeClass, PersistenceNamespace, name))
                    return true;
            }

            return false;
        }

        // One root per type, an options root when any mention is, ordered by canonical name.
        private static List<PersistenceRoot> MergeRoots(IEnumerable<PersistenceRoot?> found)
        {
            var roots = new Dictionary<INamedTypeSymbol, PersistenceRoot>(SymbolEqualityComparer.Default);
            foreach (PersistenceRoot? root in found)
            {
                if (root == null)
                    continue;
                if (!roots.TryGetValue(root.Type, out PersistenceRoot? existing) || (root.IsOptions && !existing.IsOptions))
                    roots[root.Type] = root;
            }
            return roots.Values
                .OrderBy(static root => root.Type.CanonicalName(), StringComparer.Ordinal)
                .ToList();
        }

        private static string BuildRegistration(List<PersistenceRoot> roots, Compilation compilation)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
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
            foreach (PersistenceRoot root in roots)
            {
                string code = root.Type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                if (root.IsOptions)
                {
                    string id = $"0x{Fnv1a32(root.Type.CanonicalName()):X8}U";
                    sb.AppendLine($"            PersistenceRegistry.RegisterOptions<{code}>(");
                    sb.AppendLine($"                {id},");
                    AppendTypeSchema(sb, root.Type, compilation, id);
                }
                else
                {
                    sb.AppendLine($"            PersistenceRegistry.RegisterSave<{code}>(");
                    AppendTypeSchema(sb, root.Type, compilation, "null");
                }
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        // The schema of a root: its name, display name, options id and stored fields in key order.
        private static void AppendTypeSchema(StringBuilder sb, INamedTypeSymbol type, Compilation compilation, string optionsTypeId)
        {
            const string indent = "                ";
            string name = type.CanonicalName();
            sb.AppendLine($"{indent}new PersistenceTypeSchema(");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.LiteralBody(name)}\",");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.LiteralBody(GeneratorNaming.SimpleName(name))}\",");
            sb.AppendLine($"{indent}    {optionsTypeId},");
            sb.AppendLine($"{indent}    new PersistenceFieldSchema[]");
            sb.AppendLine($"{indent}    {{");
            List<IFieldSymbol> fields = GeneratorFields.Collect(type, compilation.Assembly);
            fields.Sort((left, right) => TreeCodecGenerator.CompareUtf8(left.Name, right.Name));
            foreach (IFieldSymbol field in fields)
            {
                sb.AppendLine(
                    $"{indent}        new PersistenceFieldSchema(\"{GeneratorStrings.LiteralBody(field.Name)}\", " +
                    $"\"{GeneratorStrings.LiteralBody(field.Type.ToDisplayString())}\"),");
            }
            sb.AppendLine($"{indent}    }}));");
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
    }
}
