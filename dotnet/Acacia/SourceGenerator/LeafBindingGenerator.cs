// Roslyn incremental source generator that binds attributed behavior-graph leaf
// methods ([Condition]/[Task]/[Action]) into the managed LeafTable kernel.
//
// For every `partial class` that declares at least one leaf method, it emits a
// partial making the class implement Acacia.Engine.Behavior.ILeafProvider, an
// explicit-interface BindLeaves(LeafTable) body that registers each leaf as an
// instance-bound method-group delegate (no reflection, AOT-safe), and a static
// LeafCatalog array describing every leaf for the editor palette / validator.
//
// Diagnostics:
//   ACACIA201 - leaf method has the wrong signature for its attribute kind.
//   ACACIA202 - two leaves in the same class resolve to the same name.
//   ACACIA203 - a class with leaf methods is not declared partial.

using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public class LeafBindingGenerator : IIncrementalGenerator
    {
        private const string ConditionAttributeName = "ConditionAttribute";
        private const string TaskAttributeName = "TaskAttribute";
        private const string ActionAttributeName = "ActionAttribute";

        private const string EngineAssemblyName = "Acacia.Engine";
        private const string BehaviorNamespace = "Acacia.Engine.Behavior";

        private const string LeafTableType = "global::Acacia.Engine.Behavior.LeafTable";
        private const string LeafProviderType = "global::Acacia.Engine.Behavior.ILeafProvider";
        private const string LeafKindType = "global::Acacia.Engine.Behavior.LeafKind";
        private const string LeafCatalogEntryType = "global::Acacia.Engine.Behavior.LeafCatalogEntry";

        private static readonly DiagnosticDescriptor InvalidSignatureRule = new DiagnosticDescriptor(
            id: "ACACIA201",
            title: "Behavior leaf method has an invalid signature",
            messageFormat: "{0}",
            category: "Acacia.Behavior",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor DuplicateLeafNameRule = new DiagnosticDescriptor(
            id: "ACACIA202",
            title: "Duplicate behavior leaf name",
            messageFormat: "Leaf name '{0}' is declared more than once on '{1}'. Each [Condition]/[Task]/[Action] in a class must resolve to a unique name; use the attribute's name override to disambiguate.",
            category: "Acacia.Behavior",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor LeafRequiresPartialRule = new DiagnosticDescriptor(
            id: "ACACIA203",
            title: "Behavior leaf class must be partial",
            messageFormat: "'{0}' declares behavior leaf methods and must be declared partial so Acacia can generate its ILeafProvider implementation",
            category: "Acacia.Behavior",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<LeafClassInfo?> providerInfo =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => IsCandidateClass(node),
                    transform: static (ctx, _) => GetLeafClassInfo(ctx))
                .Where(static info => info != null);

            IncrementalValueProvider<ImmutableArray<LeafClassInfo?>> collected =
                providerInfo.Collect();

            context.RegisterSourceOutput(collected, static (spc, items) =>
            {
                // A `partial class` reaches the syntax provider once per declaration
                // but resolves to a single symbol. Merge declarations by fully
                // qualified name so we emit one provider + catalog per class and so
                // leaves split across files all participate in duplicate detection.
                Dictionary<string, LeafClassInfo> byFqn =
                    new Dictionary<string, LeafClassInfo>(System.StringComparer.Ordinal);
                foreach (LeafClassInfo? item in items)
                {
                    if (item == null)
                        continue;
                    if (byFqn.TryGetValue(item.FullyQualifiedName, out LeafClassInfo? existing))
                    {
                        existing.Leaves.AddRange(item.Leaves);
                        existing.IsPartial = existing.IsPartial && item.IsPartial;
                    }
                    else
                    {
                        byFqn[item.FullyQualifiedName] = item.Clone();
                    }
                }

                foreach (LeafClassInfo info in byFqn.Values)
                {
                    EmitForClass(spc, info);
                }
            });
        }

        private static bool IsCandidateClass(SyntaxNode node)
        {
            if (node is not ClassDeclarationSyntax classDecl)
                return false;

            foreach (MemberDeclarationSyntax member in classDecl.Members)
            {
                if (member is MethodDeclarationSyntax method && HasLeafAttribute(method))
                    return true;
            }
            return false;
        }

        private static bool HasLeafAttribute(MethodDeclarationSyntax method)
        {
            foreach (AttributeListSyntax list in method.AttributeLists)
            {
                foreach (AttributeSyntax attr in list.Attributes)
                {
                    string simpleName = SimpleAttributeName(attr);
                    if (simpleName == "Condition" || simpleName == "Task" || simpleName == "Action")
                        return true;
                }
            }
            return false;
        }

        private static string SimpleAttributeName(AttributeSyntax attr)
        {
            string name = attr.Name switch
            {
                QualifiedNameSyntax qualified => qualified.Right.Identifier.ValueText,
                IdentifierNameSyntax ident => ident.Identifier.ValueText,
                _ => attr.Name.ToString(),
            };
            // Allow both `[Condition]` and `[ConditionAttribute]` spellings.
            if (name.EndsWith("Attribute"))
                name = name.Substring(0, name.Length - "Attribute".Length);
            return name;
        }

        private static LeafClassInfo? GetLeafClassInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;

            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol)
                return null;

            List<LeafInfo> leaves = new List<LeafInfo>();
            foreach (MemberDeclarationSyntax member in classDecl.Members)
            {
                if (member is not MethodDeclarationSyntax methodDecl)
                    continue;
                if (ctx.SemanticModel.GetDeclaredSymbol(methodDecl) is not IMethodSymbol method)
                    continue;

                LeafInfo? leaf = ClassifyLeaf(method, methodDecl);
                if (leaf != null)
                    leaves.Add(leaf);
            }

            if (leaves.Count == 0)
                return null;

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = codeQualifiedName.Replace("global::", string.Empty);
            string? namespaceName = symbol.ContainingNamespace is { IsGlobalNamespace: false } ns
                ? ns.ToDisplayString()
                : null;
            bool isPartial = classDecl.Modifiers.Any(SyntaxKind.PartialKeyword);

            return new LeafClassInfo(
                fullyQualifiedName,
                namespaceName,
                symbol.Name,
                AccessibilityKeyword(symbol.DeclaredAccessibility),
                isPartial,
                classDecl.Identifier.GetLocation(),
                leaves);
        }

        private static LeafInfo? ClassifyLeaf(IMethodSymbol method, MethodDeclarationSyntax methodDecl)
        {
            LeafKind? kind = null;
            string? nameOverride = null;
            string? category = null;
            string? tooltip = null;

            foreach (AttributeData attr in method.GetAttributes())
            {
                string? attrName = attr.AttributeClass?.Name;
                if (!IsExactBehaviorType(attr.AttributeClass, attrName))
                    continue;
                LeafKind? matched = attrName switch
                {
                    ConditionAttributeName => LeafKind.Condition,
                    TaskAttributeName => LeafKind.Task,
                    ActionAttributeName => LeafKind.Action,
                    _ => (LeafKind?)null,
                };
                if (matched == null)
                    continue;

                kind = matched;

                if (attr.ConstructorArguments.Length >= 1 &&
                    attr.ConstructorArguments[0].Value is string ctorName &&
                    !string.IsNullOrEmpty(ctorName))
                {
                    nameOverride = ctorName;
                }

                foreach (KeyValuePair<string, TypedConstant> named in attr.NamedArguments)
                {
                    switch (named.Key)
                    {
                        case "Name" when named.Value.Value is string n && !string.IsNullOrEmpty(n):
                            nameOverride = n;
                            break;
                        case "Category" when named.Value.Value is string c:
                            category = c;
                            break;
                        case "Tooltip" when named.Value.Value is string t:
                            tooltip = t;
                            break;
                    }
                }

                break;
            }

            if (kind == null)
                return null;

            string registeredName = nameOverride ?? method.Name;
            string returnType = method.ReturnsVoid
                ? "void"
                : method.ReturnType.ToDisplayString(SymbolDisplayFormat.MinimallyQualifiedFormat);
            string signature = $"{returnType} {method.Name}()";

            string? signatureError = ValidateSignature(kind.Value, method);

            return new LeafInfo(
                method.Name,
                registeredName,
                kind.Value,
                signature,
                category,
                tooltip,
                signatureError,
                methodDecl.Identifier.GetLocation());
        }

        private static string? ValidateSignature(LeafKind kind, IMethodSymbol method)
        {
            bool noParams = method.Parameters.Length == 0;
            bool noTypeParams = method.TypeParameters.Length == 0;
            bool notStatic = !method.IsStatic;

            switch (kind)
            {
                case LeafKind.Condition:
                    {
                        bool returnsBool = method.ReturnType.SpecialType == SpecialType.System_Boolean;
                        if (returnsBool && noParams && noTypeParams && notStatic)
                            return null;
                        return $"[Condition] method '{method.Name}' must be a non-static parameterless method returning bool (bool {method.Name}()).";
                    }
                case LeafKind.Task:
                    {
                        bool returnsStatus =
                            method.ReturnType is INamedTypeSymbol namedReturn &&
                            IsExactBehaviorType(namedReturn, "LayerStatus");
                        if (returnsStatus && noParams && noTypeParams && notStatic)
                            return null;
                        return $"[Task] method '{method.Name}' must be a non-static parameterless method returning Acacia.Engine.Behavior.LayerStatus (LayerStatus {method.Name}()).";
                    }
                case LeafKind.Action:
                    {
                        if (method.ReturnsVoid && noParams && noTypeParams && notStatic)
                            return null;
                        return $"[Action] method '{method.Name}' must be a non-static parameterless method returning void (void {method.Name}()).";
                    }
                default:
                    return null;
            }
        }

        private static bool IsExactBehaviorType(INamedTypeSymbol? symbol, string? name)
        {
            return symbol != null &&
                name != null &&
                symbol.Name == name &&
                symbol.ContainingNamespace?.ToDisplayString() == BehaviorNamespace &&
                symbol.ContainingAssembly?.Name == EngineAssemblyName;
        }

        private static void EmitForClass(SourceProductionContext spc, LeafClassInfo info)
        {
            // Surface signature violations regardless of class shape so the author
            // sees every problem at once.
            bool hasSignatureError = false;
            foreach (LeafInfo leaf in info.Leaves)
            {
                if (leaf.SignatureError != null)
                {
                    hasSignatureError = true;
                    spc.ReportDiagnostic(Diagnostic.Create(
                        InvalidSignatureRule, leaf.Location, leaf.SignatureError));
                }
            }

            // Detect duplicate registered names (case-sensitive, matching LeafTable's
            // ordinal comparison). Report on the second+ occurrence.
            HashSet<string> seenNames = new HashSet<string>(System.StringComparer.Ordinal);
            bool hasDuplicate = false;
            foreach (LeafInfo leaf in info.Leaves)
            {
                if (!seenNames.Add(leaf.RegisteredName))
                {
                    hasDuplicate = true;
                    spc.ReportDiagnostic(Diagnostic.Create(
                        DuplicateLeafNameRule, leaf.Location, leaf.RegisteredName, info.SimpleName));
                }
            }

            if (!info.IsPartial)
            {
                spc.ReportDiagnostic(Diagnostic.Create(
                    LeafRequiresPartialRule, info.Location, info.SimpleName));
                return;
            }

            // Don't emit binding code for an inconsistent class — the reported
            // diagnostics already fail the build, and emitting against a bad
            // signature would produce confusing cascade errors.
            if (hasSignatureError || hasDuplicate)
                return;

            spc.AddSource(
                $"{HintName(info.FullyQualifiedName)}.LeafProvider.g.cs",
                SourceText.From(BuildSource(info), Encoding.UTF8));
        }

        private static string BuildSource(LeafClassInfo info)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();

            string indent = string.Empty;
            if (info.Namespace != null)
            {
                sb.AppendLine($"namespace {info.Namespace}");
                sb.AppendLine("{");
                indent = "    ";
            }

            sb.AppendLine($"{indent}{info.AccessibilityKeyword}partial class {info.SimpleName} : {LeafProviderType}");
            sb.AppendLine($"{indent}{{");

            EmitCatalog(sb, info, indent + "    ");
            sb.AppendLine();
            EmitBindLeaves(sb, info, indent + "    ");

            sb.AppendLine($"{indent}}}");

            if (info.Namespace != null)
                sb.AppendLine("}");

            return sb.ToString();
        }

        private static void EmitCatalog(StringBuilder sb, LeafClassInfo info, string indent)
        {
            sb.AppendLine($"{indent}/// <summary>Design-time descriptions of every behavior-graph leaf declared on this class.</summary>");
            sb.AppendLine($"{indent}public static readonly {LeafCatalogEntryType}[] LeafCatalog = new {LeafCatalogEntryType}[]");
            sb.AppendLine($"{indent}{{");
            foreach (LeafInfo leaf in info.Leaves)
            {
                sb.AppendLine(
                    $"{indent}    new {LeafCatalogEntryType}(" +
                    $"{Literal(leaf.RegisteredName)}, " +
                    $"{LeafKindType}.{leaf.Kind}, " +
                    $"{Literal(leaf.Signature)}, " +
                    $"{Literal(leaf.Category)}, " +
                    $"{Literal(leaf.Tooltip)}),");
            }
            sb.AppendLine($"{indent}}};");
        }

        private static void EmitBindLeaves(StringBuilder sb, LeafClassInfo info, string indent)
        {
            sb.AppendLine($"{indent}/// <inheritdoc/>");
            sb.AppendLine($"{indent}void {LeafProviderType}.BindLeaves({LeafTableType} table)");
            sb.AppendLine($"{indent}{{");
            foreach (LeafInfo leaf in info.Leaves)
            {
                string register = leaf.Kind switch
                {
                    LeafKind.Condition => "Condition",
                    LeafKind.Task => "Task",
                    LeafKind.Action => "Action",
                    _ => "Action",
                };
                sb.AppendLine($"{indent}    table.{register}({Literal(leaf.RegisteredName)}, this.{leaf.MethodName});");
            }
            sb.AppendLine($"{indent}}}");
        }

        private static string Literal(string? value)
        {
            if (value == null)
                return "null";
            return "\"" + value
                .Replace("\\", "\\\\")
                .Replace("\"", "\\\"")
                .Replace("\n", "\\n")
                .Replace("\r", "\\r")
                .Replace("\t", "\\t") + "\"";
        }

        private static string HintName(string fullyQualifiedName)
        {
            StringBuilder sb = new StringBuilder(fullyQualifiedName.Length);
            foreach (char c in fullyQualifiedName)
            {
                sb.Append(char.IsLetterOrDigit(c) ? c : '_');
            }
            return sb.ToString();
        }

        private static string AccessibilityKeyword(Accessibility accessibility)
        {
            switch (accessibility)
            {
                case Accessibility.Public: return "public ";
                case Accessibility.Internal: return "internal ";
                case Accessibility.Private: return "private ";
                case Accessibility.Protected: return "protected ";
                case Accessibility.ProtectedOrInternal: return "protected internal ";
                case Accessibility.ProtectedAndInternal: return "private protected ";
                default: return string.Empty;
            }
        }

        // Mirror of Acacia.Engine.Behavior.LeafKind so the generator stays
        // Roslyn-only and does not depend on the kernel assembly.
        private enum LeafKind
        {
            Condition,
            Task,
            Action,
        }

        private sealed class LeafInfo
        {
            public LeafInfo(
                string methodName,
                string registeredName,
                LeafKind kind,
                string signature,
                string? category,
                string? tooltip,
                string? signatureError,
                Location location)
            {
                MethodName = methodName;
                RegisteredName = registeredName;
                Kind = kind;
                Signature = signature;
                Category = category;
                Tooltip = tooltip;
                SignatureError = signatureError;
                Location = location;
            }

            public string MethodName { get; }
            public string RegisteredName { get; }
            public LeafKind Kind { get; }
            public string Signature { get; }
            public string? Category { get; }
            public string? Tooltip { get; }
            public string? SignatureError { get; }
            public Location Location { get; }
        }

        private sealed class LeafClassInfo
        {
            public LeafClassInfo(
                string fullyQualifiedName,
                string? @namespace,
                string simpleName,
                string accessibilityKeyword,
                bool isPartial,
                Location location,
                List<LeafInfo> leaves)
            {
                FullyQualifiedName = fullyQualifiedName;
                Namespace = @namespace;
                SimpleName = simpleName;
                AccessibilityKeyword = accessibilityKeyword;
                IsPartial = isPartial;
                Location = location;
                Leaves = leaves;
            }

            public string FullyQualifiedName { get; }
            public string? Namespace { get; }
            public string SimpleName { get; }
            public string AccessibilityKeyword { get; }
            public bool IsPartial { get; set; }
            public Location Location { get; }
            public List<LeafInfo> Leaves { get; }

            public LeafClassInfo Clone() => new LeafClassInfo(
                FullyQualifiedName,
                Namespace,
                SimpleName,
                AccessibilityKeyword,
                IsPartial,
                Location,
                new List<LeafInfo>(Leaves));
        }
    }
}
