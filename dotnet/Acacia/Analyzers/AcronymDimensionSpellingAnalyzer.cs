using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class AcronymDimensionSpellingAnalyzer : DiagnosticAnalyzer
    {
        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(DiagnosticDescriptors.AcronymAndDimensionSpelling);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterSymbolAction(
                AnalyzeSymbol,
                SymbolKind.NamedType,
                SymbolKind.Method,
                SymbolKind.Property,
                SymbolKind.Field,
                SymbolKind.Event
            );
        }

        private static void AnalyzeSymbol(SymbolAnalysisContext context)
        {
            ISymbol symbol = context.Symbol;
            if (symbol.IsImplicitlyDeclared || symbol.Locations.IsEmpty)
            {
                return;
            }

            Location location = symbol.Locations[0];
            if (!location.IsInSource)
            {
                return;
            }

            if (location.SourceTree != null && NameConventions.IsExemptSourceFile(location.SourceTree))
            {
                return;
            }

            if (!IsExternallyVisible(symbol))
            {
                return;
            }

            if (symbol is INamedTypeSymbol namedType)
            {
                if (NameConventions.IsExcludedInteropTypeName(namedType.Name))
                {
                    return;
                }
            }
            else
            {
                if (HasExcludedInteropContainingType(symbol))
                {
                    return;
                }

                if (symbol is IMethodSymbol method && method.MethodKind != MethodKind.Ordinary)
                {
                    return;
                }
            }

            string? reason = NameConventions.CheckSpelling(
                symbol is INamedTypeSymbol { TypeKind: TypeKind.Interface }
                && symbol.Name.Length > 1
                && symbol.Name[0] == 'I'
                && char.IsUpper(symbol.Name[1])
                    ? symbol.Name.Substring(1)
                    : symbol.Name
            );
            if (reason != null)
            {
                context.ReportDiagnostic(
                    Diagnostic.Create(DiagnosticDescriptors.AcronymAndDimensionSpelling, location, symbol.Name, reason)
                );
            }
        }

        private static bool IsExternallyVisible(ISymbol symbol)
        {
            ISymbol? current = symbol;
            while (current != null)
            {
                if (!IsVisibleAccessibility(current.DeclaredAccessibility))
                {
                    return false;
                }

                current = current.ContainingType;
            }

            return true;
        }

        private static bool IsVisibleAccessibility(Accessibility accessibility)
        {
            return accessibility == Accessibility.Public
                || accessibility == Accessibility.Protected
                || accessibility == Accessibility.ProtectedOrInternal;
        }

        private static bool HasExcludedInteropContainingType(ISymbol symbol)
        {
            INamedTypeSymbol? current = symbol.ContainingType;
            while (current != null)
            {
                if (NameConventions.IsExcludedInteropTypeName(current.Name))
                {
                    return true;
                }

                current = current.ContainingType;
            }

            return false;
        }
    }
}
