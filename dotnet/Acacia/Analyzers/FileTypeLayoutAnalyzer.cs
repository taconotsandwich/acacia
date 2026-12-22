using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.IO;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class FileTypeLayoutAnalyzer : DiagnosticAnalyzer
    {
        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(
                DiagnosticDescriptors.OneTopLevelTypePerFile,
                DiagnosticDescriptors.NonPublicNestedTypesOnly
            );

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterSyntaxTreeAction(AnalyzeSyntaxTree);
            context.RegisterSymbolAction(AnalyzeNamedType, SymbolKind.NamedType);
        }

        private static void AnalyzeSyntaxTree(SyntaxTreeAnalysisContext context)
        {
            SyntaxTree tree = context.Tree;
            if (NameConventions.IsExemptSourceFile(tree))
            {
                return;
            }

            SyntaxNode root = tree.GetRoot(context.CancellationToken);
            if (!(root is CompilationUnitSyntax unit))
            {
                return;
            }

            string filePath = NameConventions.NormalizePath(tree.FilePath);
            string fileName = Path.GetFileName(filePath);
            string fileStem = fileName.EndsWith(".cs", StringComparison.OrdinalIgnoreCase)
                ? fileName.Substring(0, fileName.Length - 3)
                : fileName;

            var topLevelTypes = new List<TopLevelDecl>();
            CollectTopLevelTypes(unit, topLevelTypes);

            if (topLevelTypes.Count == 0)
            {
                return;
            }

            if (topLevelTypes.Count > 1)
            {
                TopLevelDecl? primary = topLevelTypes.FirstOrDefault(decl =>
                    FileNameMatchesType(fileStem, decl.Name, decl.IsPartial)
                );

                for (int i = 0; i < topLevelTypes.Count; i++)
                {
                    TopLevelDecl decl = topLevelTypes[i];
                    // Foo and Foo<T> share one file: every declaration with the primary's name stays.
                    if (primary != null && string.Equals(decl.Name, primary.Name, StringComparison.Ordinal))
                    {
                        continue;
                    }

                    if (primary == null && i == 0)
                    {
                        context.ReportDiagnostic(
                            Diagnostic.Create(
                                DiagnosticDescriptors.OneTopLevelTypePerFile,
                                decl.IdentifierLocation,
                                decl.Name,
                                "file '"
                                    + fileName
                                    + "' holds "
                                    + topLevelTypes.Count
                                    + " top-level types and does not match '"
                                    + decl.Name
                                    + ".cs'"
                            )
                        );
                        continue;
                    }

                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.OneTopLevelTypePerFile,
                            decl.IdentifierLocation,
                            decl.Name,
                            "file '"
                                + fileName
                                + "' already holds another top-level type; "
                                + "move '"
                                + decl.Name
                                + "' to '"
                                + decl.Name
                                + ".cs'"
                        )
                    );
                }

                return;
            }

            TopLevelDecl only = topLevelTypes[0];
            if (!FileNameMatchesType(fileStem, only.Name, only.IsPartial))
            {
                string expected = only.IsPartial
                    ? "'" + only.Name + ".cs' or '" + only.Name + ".<Part>.cs'"
                    : "'" + only.Name + ".cs'";
                context.ReportDiagnostic(
                    Diagnostic.Create(
                        DiagnosticDescriptors.OneTopLevelTypePerFile,
                        only.IdentifierLocation,
                        only.Name,
                        "file '" + fileName + "' should be named " + expected
                    )
                );
            }
        }

        private static void AnalyzeNamedType(SymbolAnalysisContext context)
        {
            if (!(context.Symbol is INamedTypeSymbol symbol) || symbol.IsImplicitlyDeclared)
            {
                return;
            }

            // Nested types are allowed only when non-public, except the variants of a closed
            // union and the collection and awaiter helpers that nest the way .NET nests them.
            // An extension block is no type of its own: it adds members to the type it extends.
            if (symbol.ContainingType != null)
            {
                if (
                    symbol.DeclaredAccessibility == Accessibility.Public
                    && !symbol.IsExtension
                    && !IsClosedUnionVariant(symbol)
                    && !IsCollectionOrAwaiterHelper(symbol)
                )
                {
                    foreach (SyntaxReference syntaxRef in symbol.DeclaringSyntaxReferences)
                    {
                        if (NameConventions.IsExemptSourceFile(syntaxRef.SyntaxTree))
                        {
                            continue;
                        }

                        SyntaxNode node = syntaxRef.GetSyntax(context.CancellationToken);
                        Location loc = IdentifierLocation(node);
                        context.ReportDiagnostic(
                            Diagnostic.Create(DiagnosticDescriptors.NonPublicNestedTypesOnly, loc, symbol.Name)
                        );
                    }
                }

                return;
            }

            // Cross-file partial folder rule: all authored partial parts of a top-level type
            // must live in the same folder.
            if (symbol.DeclaringSyntaxReferences.Length > 1)
            {
                string? canonicalFolder = null;
                var partEntries = new List<(string Folder, string FileName, Location Location)>();

                foreach (SyntaxReference syntaxRef in symbol.DeclaringSyntaxReferences)
                {
                    if (NameConventions.IsExemptSourceFile(syntaxRef.SyntaxTree))
                    {
                        continue;
                    }

                    string normalized = NameConventions.NormalizePath(syntaxRef.SyntaxTree.FilePath);
                    string folder = FolderOf(normalized);
                    string fileName = Path.GetFileName(normalized);
                    SyntaxNode node = syntaxRef.GetSyntax(context.CancellationToken);
                    Location loc = IdentifierLocation(node);
                    partEntries.Add((folder, fileName, loc));

                    if (string.Equals(fileName, symbol.Name + ".cs", StringComparison.Ordinal))
                    {
                        canonicalFolder = folder;
                    }
                }

                if (partEntries.Count <= 1)
                {
                    return;
                }

                if (canonicalFolder == null)
                {
                    canonicalFolder = partEntries
                        .Select(entry => entry.Folder)
                        .OrderBy(folder => folder, StringComparer.Ordinal)
                        .First();
                }

                foreach ((string folder, string fileName, Location loc) in partEntries)
                {
                    if (!string.Equals(folder, canonicalFolder, StringComparison.Ordinal))
                    {
                        context.ReportDiagnostic(
                            Diagnostic.Create(
                                DiagnosticDescriptors.OneTopLevelTypePerFile,
                                loc,
                                symbol.Name,
                                "partial part '" + fileName + "' is in a different folder than '" + symbol.Name + ".cs'"
                            )
                        );
                    }
                }
            }
        }

        /// <summary>
        /// A closed union variant: a sealed type nested directly in the abstract type it derives from.
        /// </summary>
        private static bool IsClosedUnionVariant(INamedTypeSymbol symbol)
        {
            INamedTypeSymbol container = symbol.ContainingType;
            return symbol.IsSealed
                && container.IsAbstract
                && symbol.BaseType != null
                && SymbolEqualityComparer.Default.Equals(
                    symbol.BaseType.OriginalDefinition,
                    container.OriginalDefinition
                );
        }

        /// <summary>
        /// A collection's <c>Enumerator</c>, <c>KeyCollection</c> or <c>ValueCollection</c>, or an
        /// awaitable's <c>Awaiter</c>, recognised by its name and the interface that makes it one.
        /// </summary>
        private static bool IsCollectionOrAwaiterHelper(INamedTypeSymbol symbol)
        {
            string? requiredInterface = symbol.Name switch
            {
                "Enumerator" => "System.Collections.IEnumerator",
                "KeyCollection" => "System.Collections.IEnumerable",
                "ValueCollection" => "System.Collections.IEnumerable",
                "Awaiter" => "System.Runtime.CompilerServices.INotifyCompletion",
                _ => null,
            };

            return requiredInterface != null
                && symbol.AllInterfaces.Any(iface =>
                    string.Equals(
                        iface.OriginalDefinition.ToDisplayString(),
                        requiredInterface,
                        StringComparison.Ordinal
                    )
                );
        }

        private static void CollectTopLevelTypes(SyntaxNode container, List<TopLevelDecl> result)
        {
            foreach (SyntaxNode child in container.ChildNodes())
            {
                if (child is BaseNamespaceDeclarationSyntax ns)
                {
                    CollectTopLevelTypes(ns, result);
                }
                else if (child is BaseTypeDeclarationSyntax typeDecl)
                {
                    bool isPartial = typeDecl.Modifiers.Any(token => token.IsKind(SyntaxKind.PartialKeyword));
                    result.Add(
                        new TopLevelDecl(typeDecl.Identifier.ValueText, isPartial, typeDecl.Identifier.GetLocation())
                    );
                }
                else if (child is DelegateDeclarationSyntax delegateDecl)
                {
                    result.Add(
                        new TopLevelDecl(
                            delegateDecl.Identifier.ValueText,
                            false,
                            delegateDecl.Identifier.GetLocation()
                        )
                    );
                }
            }
        }

        private static bool FileNameMatchesType(string fileStem, string typeName, bool isPartial)
        {
            if (string.Equals(fileStem, typeName, StringComparison.Ordinal))
            {
                return true;
            }

            if (!isPartial)
            {
                return false;
            }

            string prefix = typeName + ".";
            return fileStem.StartsWith(prefix, StringComparison.Ordinal) && fileStem.Length > prefix.Length;
        }

        private static string FolderOf(string normalizedPath)
        {
            int lastSlash = normalizedPath.LastIndexOf('/');
            return lastSlash >= 0 ? normalizedPath.Substring(0, lastSlash) : string.Empty;
        }

        private static Location IdentifierLocation(SyntaxNode node)
        {
            if (node is BaseTypeDeclarationSyntax typeDecl)
            {
                return typeDecl.Identifier.GetLocation();
            }

            if (node is DelegateDeclarationSyntax delegateDecl)
            {
                return delegateDecl.Identifier.GetLocation();
            }

            return node.GetLocation();
        }

        private sealed class TopLevelDecl
        {
            public TopLevelDecl(string name, bool isPartial, Location identifierLocation)
            {
                Name = name;
                IsPartial = isPartial;
                IdentifierLocation = identifierLocation;
            }

            public string Name { get; }
            public bool IsPartial { get; }
            public Location IdentifierLocation { get; }
        }
    }
}
