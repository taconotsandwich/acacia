// Roslyn incremental source generator that validates call sites to
// TweenBinding.Of<T>(...) and TweenBinding.OfColor<T>(...) at build time.
// The actual binding resolution happens at runtime via the cached
// expression walker; this generator's only job is to refuse to compile
// code whose selector targets a field of the wrong type.

using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    [Generator]
    public class TweenBindingGenerator : IIncrementalGenerator
    {
        private const string TweenBindingTypeName = "TweenBinding";
        private const string OfMethodName = "Of";
        private const string OfColorMethodName = "OfColor";

        private static readonly DiagnosticDescriptor SelectorTypeRule = new DiagnosticDescriptor(
            id: "ACACIA_TWEEN_001",
            title: "TweenBinding selector must target a float or Vector4 field",
            messageFormat: "{0}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<TweenBindingViolation?> violationProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is InvocationExpressionSyntax,
                    transform: static (ctx, _) => InspectInvocation(ctx))
                .Where(static v => v != null);

            context.RegisterSourceOutput(violationProvider, static (spc, violation) =>
            {
                spc.ReportDiagnostic(Diagnostic.Create(
                    SelectorTypeRule,
                    violation!.Location,
                    violation.Message));
            });
        }

        private static TweenBindingViolation? InspectInvocation(GeneratorSyntaxContext ctx)
        {
            InvocationExpressionSyntax invocation = (InvocationExpressionSyntax)ctx.Node;

            // The call shape we care about: TweenBinding.Of<T>(...) or TweenBinding.OfColor<T>(...).
            // The receiver expression is "TweenBinding" and the method name carries
            // the generic argument list. Walk down to confirm.
            if (invocation.Expression is not MemberAccessExpressionSyntax memberAccess)
                return null;

            string? methodName = null;
            if (memberAccess.Name is GenericNameSyntax generic)
                methodName = generic.Identifier.ValueText;
            else if (memberAccess.Name is IdentifierNameSyntax ident)
                methodName = ident.Identifier.ValueText;

            if (methodName != OfMethodName && methodName != OfColorMethodName)
                return null;

            // Resolve the receiver's symbol to confirm it's our TweenBinding.
            SymbolInfo receiverSymbol = ctx.SemanticModel.GetSymbolInfo(memberAccess.Expression);
            INamedTypeSymbol? receiverType = receiverSymbol.Symbol switch
            {
                INamedTypeSymbol nts => nts,
                _ => null,
            };
            if (receiverType == null || receiverType.Name != TweenBindingTypeName)
                return null;

            // Pin down the called method via the model: this also resolves the
            // generic substitution so we know the concrete T.
            SymbolInfo methodSymbol = ctx.SemanticModel.GetSymbolInfo(invocation);
            IMethodSymbol? method = methodSymbol.Symbol as IMethodSymbol;
            if (method == null && methodSymbol.CandidateSymbols.Length > 0)
                method = methodSymbol.CandidateSymbols[0] as IMethodSymbol;
            if (method == null)
                return null;

            // First argument is the lambda selector. Skip if absent.
            if (invocation.ArgumentList.Arguments.Count == 0)
                return null;

            ArgumentSyntax firstArg = invocation.ArgumentList.Arguments[0];
            if (firstArg.Expression is not LambdaExpressionSyntax lambda)
                return null;

            // We only validate the simple "h => h.Field" shape. Anything more
            // exotic (block body, chained access, conversion) is left to the
            // runtime to reject -- we keep the build-time signal narrow and
            // false-positive-free.
            ExpressionSyntax? body = lambda switch
            {
                SimpleLambdaExpressionSyntax simple when simple.Body is ExpressionSyntax expr => expr,
                ParenthesizedLambdaExpressionSyntax parenth when parenth.Body is ExpressionSyntax expr => expr,
                _ => null,
            };
            if (body is not MemberAccessExpressionSyntax fieldAccess)
                return null;

            ISymbol? fieldSymbol = ctx.SemanticModel.GetSymbolInfo(fieldAccess).Symbol;
            IFieldSymbol? field = fieldSymbol as IFieldSymbol;
            if (field == null)
                return null;

            string ownerTypeName = method.TypeArguments.Length == 1
                ? method.TypeArguments[0].Name
                : (field.ContainingType?.Name ?? "<unknown>");

            bool expectFloat = methodName == OfMethodName;
            bool isFloat = field.Type.SpecialType == SpecialType.System_Single;
            bool isVector4 =
                field.Type.Name == "Vector4" &&
                field.Type.ContainingNamespace?.ToDisplayString() == "System.Numerics";

            string actualTypeName = field.Type.ToDisplayString();

            if (expectFloat && !isFloat)
            {
                string message =
                    $"TweenBinding.Of<{ownerTypeName}> field '{ownerTypeName}.{field.Name}' must be of type float, got '{actualTypeName}'.";
                return new TweenBindingViolation(fieldAccess.GetLocation(), message);
            }
            if (!expectFloat && !isVector4)
            {
                string message =
                    $"TweenBinding.OfColor<{ownerTypeName}> field '{ownerTypeName}.{field.Name}' must be of type System.Numerics.Vector4, got '{actualTypeName}'.";
                return new TweenBindingViolation(fieldAccess.GetLocation(), message);
            }

            return null;
        }
    }

    internal sealed class TweenBindingViolation : System.IEquatable<TweenBindingViolation>
    {
        public Location Location { get; }
        public string Message { get; }

        public TweenBindingViolation(Location location, string message)
        {
            Location = location;
            Message = message;
        }

        public bool Equals(TweenBindingViolation? other)
        {
            if (other is null) return false;
            if (ReferenceEquals(this, other)) return true;
            return Message == other.Message && Location.Equals(other.Location);
        }

        public override bool Equals(object? obj) => Equals(obj as TweenBindingViolation);

        public override int GetHashCode()
        {
            unchecked
            {
                int hash = 17;
                hash = hash * 31 + Message.GetHashCode();
                hash = hash * 31 + Location.GetHashCode();
                return hash;
            }
        }
    }
}
