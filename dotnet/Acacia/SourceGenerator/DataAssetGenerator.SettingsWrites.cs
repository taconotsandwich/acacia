// Project settings are shared by every reader, so a script that writes to one is an error.

using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class DataAssetGenerator
    {
        private static readonly DiagnosticDescriptor SettingsWriteRule = new DiagnosticDescriptor(
            id: "ACACIA018",
            title: "Project settings are read only",
            messageFormat: "'{0}' holds project settings, which are read only. Set the values of a new instance in its "
                + "object initializer.",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        private static void ReportSettingsWrites(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<(string Type, Location Location)?> writes = context
                .SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => WrittenMember(node) != null,
                    transform: static (ctx, _) => SettingsWrite(ctx)
                )
                .Where(static write => write != null);

            context.RegisterSourceOutput(writes, static (spc, write) =>
                spc.ReportDiagnostic(Diagnostic.Create(SettingsWriteRule, write!.Value.Location, write.Value.Type))
            );
        }

        /// <summary>The <c>a.b</c> that <paramref name="node"/> writes to, or writes inside of.</summary>
        private static MemberAccessExpressionSyntax? WrittenMember(SyntaxNode node)
        {
            ExpressionSyntax? target = node switch
            {
                AssignmentExpressionSyntax assignment => assignment.Left,
                PrefixUnaryExpressionSyntax prefix
                    when prefix.IsKind(SyntaxKind.PreIncrementExpression)
                        || prefix.IsKind(SyntaxKind.PreDecrementExpression) => prefix.Operand,
                PostfixUnaryExpressionSyntax postfix
                    when postfix.IsKind(SyntaxKind.PostIncrementExpression)
                        || postfix.IsKind(SyntaxKind.PostDecrementExpression) => postfix.Operand,
                ArgumentSyntax argument
                    when argument.RefKindKeyword.IsKind(SyntaxKind.RefKeyword)
                        || argument.RefKindKeyword.IsKind(SyntaxKind.OutKeyword) => argument.Expression,
                _ => null,
            };
            return target == null ? null : InnermostMember(target);
        }

        private static MemberAccessExpressionSyntax? InnermostMember(ExpressionSyntax expression) =>
            expression switch
            {
                MemberAccessExpressionSyntax member => member,
                ElementAccessExpressionSyntax element => InnermostMember(element.Expression),
                ParenthesizedExpressionSyntax parenthesized => InnermostMember(parenthesized.Expression),
                _ => null,
            };

        private static (string Type, Location Location)? SettingsWrite(GeneratorSyntaxContext ctx)
        {
            MemberAccessExpressionSyntax? member = WrittenMember(ctx.Node);
            while (member != null)
            {
                if (
                    ctx.SemanticModel.GetTypeInfo(member.Expression).Type is INamedTypeSymbol type
                    && GetProjectSettingsName(type) != null
                    && !IsInside(ctx, type)
                )
                {
                    return (type.Name, member.GetLocation());
                }
                member = InnermostMember(member.Expression);
            }
            return null;
        }

        private static bool IsInside(GeneratorSyntaxContext ctx, INamedTypeSymbol type) =>
            ctx
                .Node.Ancestors()
                .OfType<TypeDeclarationSyntax>()
                .Any(declaration =>
                    SymbolEqualityComparer.Default.Equals(ctx.SemanticModel.GetDeclaredSymbol(declaration), type)
                );
    }
}
