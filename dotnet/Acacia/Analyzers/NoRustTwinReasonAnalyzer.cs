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
        internal static bool IsNoRustTwinMarker(INamedTypeSymbol? type) =>
            type?.ToDisplayString() == "Acacia.NoRustTwinAttribute";

        internal static bool IsNoCSharpTwinMarker(INamedTypeSymbol? type) =>
            type?.ToDisplayString() == "Acacia.NoCSharpTwinAttribute";

        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(DiagnosticDescriptors.TwinMarkerNeedsReason);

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
            if (!(symbol is IMethodSymbol constructor))
            {
                return;
            }

            bool noCSharpTwin = IsNoCSharpTwinMarker(constructor.ContainingType);
            if (!noCSharpTwin && !IsNoRustTwinMarker(constructor.ContainingType))
            {
                return;
            }

            AttributeArgumentSyntax? reasonArgument = FindArgument(attribute, constructor, "reason");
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
                    DiagnosticDescriptors.TwinMarkerNeedsReason,
                    attribute.GetLocation(),
                    noCSharpTwin ? "NoCSharpTwin" : "NoRustTwin",
                    noCSharpTwin
                        ? DescribeRustPath(context, FindArgument(attribute, constructor, "rustPath"))
                        : DescribeTarget(attribute),
                    noCSharpTwin ? "C#" : "Rust"
                )
            );
        }

        private static AttributeArgumentSyntax? FindArgument(
            AttributeSyntax attribute,
            IMethodSymbol constructor,
            string parameterName
        )
        {
            SeparatedSyntaxList<AttributeArgumentSyntax> arguments = attribute.ArgumentList?.Arguments
                ?? default(SeparatedSyntaxList<AttributeArgumentSyntax>);
            foreach (AttributeArgumentSyntax argument in arguments)
            {
                if (argument.NameColon?.Name.Identifier.Text == parameterName)
                {
                    return argument;
                }
            }

            for (int index = 0; index < constructor.Parameters.Length && index < arguments.Count; index++)
            {
                AttributeArgumentSyntax positional = arguments[index];
                if (
                    constructor.Parameters[index].Name == parameterName
                    && positional.NameColon == null
                    && positional.NameEquals == null
                )
                {
                    return positional;
                }
            }

            return null;
        }

        private static string DescribeRustPath(SyntaxNodeAnalysisContext context, AttributeArgumentSyntax? argument)
        {
            if (argument != null)
            {
                Optional<object?> path = context.SemanticModel.GetConstantValue(
                    argument.Expression,
                    context.CancellationToken
                );
                if (path.HasValue && path.Value is string text)
                {
                    return text;
                }
            }

            return "item";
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
