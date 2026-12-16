using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class NamespaceFolderAnalyzer : DiagnosticAnalyzer
    {
        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(DiagnosticDescriptors.NamespaceEqualsFolder);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterSyntaxTreeAction(AnalyzeSyntaxTree);
        }

        private static void AnalyzeSyntaxTree(SyntaxTreeAnalysisContext context)
        {
            SyntaxTree tree = context.Tree;
            if (NameConventions.IsExemptSourceFile(tree))
            {
                return;
            }

            string? expected = NameConventions.ExpectedNamespaceFromPath(tree.FilePath);
            if (expected == null)
            {
                return;
            }

            SyntaxNode root = tree.GetRoot(context.CancellationToken);
            if (!(root is CompilationUnitSyntax unit))
            {
                return;
            }

            var namespaces = new List<BaseNamespaceDeclarationSyntax>();
            CollectNamespaces(unit, namespaces);

            if (namespaces.Count == 0)
            {
                MemberDeclarationSyntax? firstTopType = unit.Members.FirstOrDefault(member =>
                    member is BaseTypeDeclarationSyntax || member is DelegateDeclarationSyntax
                );
                if (firstTopType != null)
                {
                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.NamespaceEqualsFolder,
                            firstTopType.GetLocation(),
                            "<global>",
                            expected
                        )
                    );
                }

                return;
            }

            foreach (BaseNamespaceDeclarationSyntax ns in namespaces)
            {
                // Skip outer wrapper namespaces that only contain nested namespace declarations.
                if (ns.Members.Count > 0 && ns.Members.All(member => member is BaseNamespaceDeclarationSyntax))
                {
                    continue;
                }

                string actual = FullNamespaceName(ns);
                if (!string.Equals(actual, expected, StringComparison.Ordinal))
                {
                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.NamespaceEqualsFolder,
                            ns.Name.GetLocation(),
                            actual,
                            expected
                        )
                    );
                }
            }
        }

        private static void CollectNamespaces(SyntaxNode container, List<BaseNamespaceDeclarationSyntax> result)
        {
            foreach (SyntaxNode child in container.ChildNodes())
            {
                if (child is BaseNamespaceDeclarationSyntax ns)
                {
                    result.Add(ns);
                    CollectNamespaces(ns, result);
                }
            }
        }

        private static string FullNamespaceName(BaseNamespaceDeclarationSyntax ns)
        {
            var parts = new Stack<string>();
            SyntaxNode? current = ns;
            while (current != null)
            {
                if (current is BaseNamespaceDeclarationSyntax decl)
                {
                    parts.Push(decl.Name.ToString());
                }

                current = current.Parent;
            }

            return string.Join(".", parts);
        }
    }
}
