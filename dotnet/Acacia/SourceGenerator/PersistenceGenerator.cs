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

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<PersistenceRoot?> optionsProvider = context
                .SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetOptionsRoot(ctx)
                )
                .Where(static root => root != null);

            IncrementalValuesProvider<PersistenceRoot?> saveProvider = context
                .SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is InvocationExpressionSyntax,
                    transform: static (ctx, _) => GetSaveRoot(ctx)
                )
                .Where(static root => root != null);

            IncrementalValueProvider<(
                ImmutableArray<PersistenceRoot?> Options,
                ImmutableArray<PersistenceRoot?> Saves
            )> roots = optionsProvider.Collect().Combine(saveProvider.Collect());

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
                    Diagnostic? diagnostic = checker.Check(root);
                    if (diagnostic == null)
                        continue;
                    spc.ReportDiagnostic(diagnostic);
                    failed = true;
                }
                if (failed)
                    return;

                spc.AddSource(
                    "PersistenceRegistration.g.cs",
                    SourceText.From(BuildRegistration(found, compilation), Encoding.UTF8)
                );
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
                if (
                    !roots.TryGetValue(root.Type, out PersistenceRoot? existing)
                    || (root.IsOptions && !existing.IsOptions)
                )
                    roots[root.Type] = root;
            }
            return roots.Values.OrderBy(static root => root.Type.CanonicalName(), StringComparer.Ordinal).ToList();
        }

        private static string BuildRegistration(List<PersistenceRoot> roots, Compilation compilation)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System.Runtime.CompilerServices;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class PersistenceRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        [ModuleInitializer]");
            sb.AppendLine("        internal static void Initialize()");
            sb.AppendLine("        {");
            sb.AppendLine(
                "            if (!global::Acacia.Engine.CompilerServices.ScriptRuntime.IsInEditorPluginContext)"
            );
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
                    string id = $"0x{GeneratorTypes.TypeId(root.Type.CanonicalName()):X16}UL";
                    sb.AppendLine(
                        $"            global::Acacia.Engine.CompilerServices.PersistenceRegistry"
                            + $".RegisterOptions<{code}>("
                    );
                    sb.AppendLine($"                {id},");
                    AppendTypeSchema(sb, root.Type, compilation, id);
                }
                else
                {
                    sb.AppendLine(
                        $"            global::Acacia.Engine.CompilerServices.PersistenceRegistry"
                            + $".RegisterSave<{code}>("
                    );
                    AppendTypeSchema(sb, root.Type, compilation, "null");
                }
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        // The schema of a root: its name, display name, options id and stored fields in key order.
        private static void AppendTypeSchema(
            StringBuilder sb,
            INamedTypeSymbol type,
            Compilation compilation,
            string optionsTypeId
        )
        {
            const string indent = "                ";
            string name = type.CanonicalName();
            sb.AppendLine($"{indent}new global::Acacia.Engine.CompilerServices.PersistenceTypeSchema(");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.LiteralBody(name)}\",");
            sb.AppendLine($"{indent}    \"{GeneratorStrings.LiteralBody(GeneratorNaming.SimpleName(name))}\",");
            sb.AppendLine($"{indent}    {optionsTypeId},");
            sb.AppendLine($"{indent}    new global::Acacia.Engine.CompilerServices.PersistenceFieldSchema[]");
            sb.AppendLine($"{indent}    {{");
            List<IFieldSymbol> fields = GeneratorFields.Collect(type, compilation.Assembly);
            fields.Sort(
                (left, right) =>
                    TreeCodecGenerator.CompareUtf8(
                        Acacia.Shared.AcaciaNaming.StoredKey(left.Name),
                        Acacia.Shared.AcaciaNaming.StoredKey(right.Name)
                    )
            );
            foreach (IFieldSymbol field in fields)
            {
                sb.AppendLine(
                    $"{indent}        new global::Acacia.Engine.CompilerServices.PersistenceFieldSchema("
                        + $"\"{GeneratorStrings.LiteralBody(Acacia.Shared.AcaciaNaming.StoredKey(field.Name))}\", "
                        + $"\"{GeneratorStrings.LiteralBody(field.Type.ToDisplayString())}\"),"
                );
            }
            sb.AppendLine($"{indent}    }}));");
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

        // Finds why a save or options root cannot be stored. The generated code must name the root,
        // the tree codec stores only [Serializable] types, and loading creates the root through its
        // parameterless constructor. A root declared in this compilation must also have a tree
        // codec: the compilation's tree codec model says which field leaves it without one. A root
        // from another assembly gets its codec there.
        private sealed class RootChecker
        {
            private readonly Compilation _compilation;
            private Dictionary<ISymbol, TreeCodecGenerator.ObjectModel>? _objects;

            public RootChecker(Compilation compilation)
            {
                _compilation = compilation;
            }

            public Diagnostic? Check(PersistenceRoot root)
            {
                INamedTypeSymbol type = root.Type;
                string storage = root.IsOptions ? "an options type" : "a save";
                string? reason = RootProblem(type);
                if (reason != null)
                {
                    return Diagnostic.Create(
                        SerializationDiagnostics.UnstorableTypeRule,
                        type.Locations.FirstOrDefault() ?? Location.None,
                        type.ToDisplayString(),
                        storage,
                        reason
                    );
                }
                TreeCodecGenerator.Problem? problem = Declared(type) ? Objects()[type].Problem : null;
                return problem == null ? null : SerializationDiagnostics.For(problem, type, storage);
            }

            // Why the root itself cannot be stored, or null when only its fields are left to check.
            private string? RootProblem(INamedTypeSymbol type)
            {
                if (!_compilation.IsSymbolAccessibleWithin(type, _compilation.Assembly))
                    return "generated code cannot name the type";
                if (!GeneratorTypes.HasSerializableAttribute(type))
                    return "the type must be marked [Serializable]";
                if (!GeneratorTypes.HasCallableParameterlessConstructor(type, _compilation))
                    return "the type needs an accessible parameterless constructor";
                if (Declared(type) && !Objects().ContainsKey(type))
                    return "the type has no tree codec";
                return null;
            }

            private bool Declared(INamedTypeSymbol type) =>
                SymbolEqualityComparer.Default.Equals(
                    type.OriginalDefinition.ContainingAssembly,
                    _compilation.Assembly
                );

            private Dictionary<ISymbol, TreeCodecGenerator.ObjectModel> Objects()
            {
                if (_objects != null)
                    return _objects;
                var builder = new TreeCodecGenerator.ModelBuilder(_compilation);
                builder.AddRoots();
                builder.Complete();
                builder.Resolve();
                _objects = builder.Objects.ToDictionary<
                    TreeCodecGenerator.ObjectModel,
                    ISymbol,
                    TreeCodecGenerator.ObjectModel
                >(static model => model.Symbol, static model => model, SymbolEqualityComparer.Default);
                return _objects;
            }
        }
    }
}
