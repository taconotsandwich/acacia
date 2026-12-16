using System;
using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed class NoRustTwinReasonAnalyzer : DiagnosticAnalyzer
    {
        internal static bool IsMarker(INamedTypeSymbol? type) =>
            type?.ToDisplayString() == "Acacia.NoRustTwinAttribute";

        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(DiagnosticDescriptors.NoRustTwinNeedsReason);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterSyntaxNodeAction(AnalyzeAttribute, SyntaxKind.Attribute);
        }

        private static void AnalyzeAttribute(SyntaxNodeAnalysisContext context)
        {
            var attribute = (AttributeSyntax)context.Node;
            SymbolInfo info = context.SemanticModel.GetSymbolInfo(attribute, context.CancellationToken);
            ISymbol? symbol = info.Symbol ?? (info.CandidateSymbols.Length > 0 ? info.CandidateSymbols[0] : null);
            if (!(symbol is IMethodSymbol constructor) || !IsMarker(constructor.ContainingType))
            {
                return;
            }

            AttributeArgumentSyntax? reasonArgument =
                attribute.ArgumentList?.Arguments.Count > 0 ? attribute.ArgumentList.Arguments[0] : null;
            Optional<object?> reason =
                reasonArgument == null
                    ? default
                    : context.SemanticModel.GetConstantValue(reasonArgument.Expression, context.CancellationToken);
            if (reason.HasValue && reason.Value is string text && text.Trim().Length > 0)
            {
                return;
            }

            context.ReportDiagnostic(
                Diagnostic.Create(
                    DiagnosticDescriptors.NoRustTwinNeedsReason,
                    attribute.GetLocation(),
                    DescribeTarget(attribute)
                )
            );
        }

        private static string DescribeTarget(AttributeSyntax attribute)
        {
            SyntaxNode? declaration = attribute.Parent?.Parent;
            switch (declaration)
            {
                case BaseTypeDeclarationSyntax type:
                    return type.Identifier.Text;
                case MethodDeclarationSyntax method:
                    return method.Identifier.Text;
                case PropertyDeclarationSyntax property:
                    return property.Identifier.Text;
                case EnumMemberDeclarationSyntax member:
                    return member.Identifier.Text;
                case BaseFieldDeclarationSyntax field:
                    return field.Declaration.ToString();
                default:
                    return declaration?.Kind().ToString() ?? "item";
            }
        }
    }
}
