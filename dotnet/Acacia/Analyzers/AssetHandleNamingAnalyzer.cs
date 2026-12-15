using System;
using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class AssetHandleNamingAnalyzer : DiagnosticAnalyzer
    {
        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(DiagnosticDescriptors.AssetHandleSuffix);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterCompilationStartAction(startContext =>
            {
                INamedTypeSymbol? assetType =
                    startContext.Compilation.GetTypeByMetadataName("Acacia.Engine.Asset");
                if (assetType == null)
                {
                    return;
                }

                startContext.RegisterSymbolAction(
                    symbolContext => AnalyzeNamedType(symbolContext, assetType),
                    SymbolKind.NamedType);
            });
        }

        private static void AnalyzeNamedType(SymbolAnalysisContext context, INamedTypeSymbol assetType)
        {
            if (!(context.Symbol is INamedTypeSymbol typeSymbol))
            {
                return;
            }

            if (typeSymbol.TypeKind != TypeKind.Class
                || typeSymbol.IsImplicitlyDeclared
                || SymbolEqualityComparer.Default.Equals(typeSymbol, assetType)
                || !DerivesFrom(typeSymbol, assetType))
            {
                return;
            }

            if (typeSymbol.Locations.IsEmpty)
            {
                return;
            }

            Location location = typeSymbol.Locations[0];
            if (location.SourceTree != null && NameConventions.IsExemptSourceFile(location.SourceTree))
            {
                return;
            }

            if (!typeSymbol.Name.EndsWith("Asset", StringComparison.Ordinal))
            {
                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.AssetHandleSuffix,
                    location,
                    typeSymbol.Name));
            }
        }

        private static bool DerivesFrom(INamedTypeSymbol candidate, INamedTypeSymbol baseType)
        {
            INamedTypeSymbol? current = candidate.BaseType;
            while (current != null)
            {
                if (SymbolEqualityComparer.Default.Equals(current, baseType))
                {
                    return true;
                }

                current = current.BaseType;
            }

            return false;
        }
    }
}
