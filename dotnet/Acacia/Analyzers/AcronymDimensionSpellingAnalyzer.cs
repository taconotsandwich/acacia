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
                SymbolKind.Event);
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

            if (symbol is INamedTypeSymbol namedType)
            {
                if (NameConventions.IsExcludedInteropTypeName(namedType.Name))
                {
                    return;
                }
            }
            else
            {
                if (symbol.ContainingType != null
                    && NameConventions.IsExcludedInteropTypeName(symbol.ContainingType.Name))
                {
                    return;
                }

                if (symbol is IMethodSymbol method
                    && method.MethodKind != MethodKind.Ordinary
                    && method.MethodKind != MethodKind.LocalFunction)
                {
                    return;
                }
            }

            string? reason = NameConventions.CheckUiAndDimensionSpelling(symbol.Name);
            if (reason != null)
            {
                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.AcronymAndDimensionSpelling,
                    location,
                    symbol.Name,
                    reason));
            }
        }
    }
}
