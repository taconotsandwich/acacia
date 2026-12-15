using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class ObsoleteUsageAnalyzer : DiagnosticAnalyzer
    {
        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(DiagnosticDescriptors.NoObsoleteAttribute);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterCompilationStartAction(startContext =>
            {
                INamedTypeSymbol? obsoleteType =
                    startContext.Compilation.GetTypeByMetadataName("System.ObsoleteAttribute");
                if (obsoleteType == null)
                {
                    return;
                }

                startContext.RegisterSymbolAction(
                    symbolContext => AnalyzeSymbol(symbolContext, obsoleteType),
                    SymbolKind.NamedType,
                    SymbolKind.Method,
                    SymbolKind.Property,
                    SymbolKind.Field,
                    SymbolKind.Event);
            });
        }

        private static void AnalyzeSymbol(SymbolAnalysisContext context, INamedTypeSymbol obsoleteType)
        {
            ISymbol symbol = context.Symbol;
            if (symbol.IsImplicitlyDeclared)
            {
                return;
            }

            foreach (AttributeData attribute in symbol.GetAttributes())
            {
                if (!SymbolEqualityComparer.Default.Equals(attribute.AttributeClass, obsoleteType))
                {
                    continue;
                }

                Location location = symbol.Locations.IsEmpty ? Location.None : symbol.Locations[0];
                if (attribute.ApplicationSyntaxReference != null)
                {
                    if (NameConventions.IsExemptSourceFile(attribute.ApplicationSyntaxReference.SyntaxTree))
                    {
                        continue;
                    }

                    location = attribute.ApplicationSyntaxReference.GetSyntax(context.CancellationToken)
                        .GetLocation();
                }
                else if (location.SourceTree != null && NameConventions.IsExemptSourceFile(location.SourceTree))
                {
                    continue;
                }

                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.NoObsoleteAttribute,
                    location,
                    symbol.Name));
            }
        }
    }
}
