using System.Linq;
using System.Text;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private sealed class RouteModel
        {
            public IMethodSymbol Method = null!;
            public string Name = "";
            public string Description = "";
            public string Scope = "";
            public string Kind = "";
            public bool Agent;
            public bool Await;
            public ITypeSymbol? Result;
        }

        private static void AddRoute(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            AttributeData attribute
        )
        {
            var name = attribute.ConstructorArguments.FirstOrDefault().Value as string;
            var result = RouteResult(method.ReturnType, out var awaitResult);
            var scope = RouteArgument(attribute, "Scope") is { } scopeValue ? EnumMember(scopeValue) : null;
            var kind = RouteArgument(attribute, "Kind") is { } kindValue ? EnumMember(kindValue) : null;
            var error = EditorDeclarationValidation.RouteNameError(name, scope);
            if (error is not null)
                error = $"name '{name}': {error}";
            else if (kind is null)
                error = "the kind must be Query or Mutation.";
            else if (RouteArgument(attribute, "Agent")?.Value is not bool)
                error = "Agent must say whether an agent may list and run the route.";
            else if (scan.Routes.Any(route => route.Name == name))
                error = $"another route already declares '{name}'.";
            else if (
                !method.IsStatic
                || method.IsGenericMethod
                || (method.IsAsync && !awaitResult)
                || method.ReturnsByRef
                || method.ReturnsByRefReadonly
                || IsInGenericType(method.ContainingType)
                || !compilation.IsSymbolAccessibleWithin(method, compilation.Assembly)
            )
                error = "the method must be accessible, static and not generic; async void is unsupported.";
            else if (
                method.Parameters.Any(parameter =>
                    parameter.RefKind != RefKind.None
                    || parameter.IsParams
                    || parameter.HasExplicitDefaultValue
                    || (!RouteCancellation(parameter.Type) && !RouteValueType(parameter.Type))
                )
                || method.Parameters.Count(parameter => RouteCancellation(parameter.Type)) > 1
                || (result is not null && !RouteValueType(result))
            )
                error =
                    "the method needs owned JSON arguments and results and at most one injected CancellationToken; "
                    + "ref, out, params, optional parameters and delegates are unsupported.";
            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, $"[Route] on '{method.ToDisplayString()}': {error}");
                return;
            }
            scan.Routes.Add(
                new RouteModel
                {
                    Method = method,
                    Name = name!,
                    Await = awaitResult,
                    Result = result,
                    Description = RouteArgument(attribute, "Description")?.Value as string ?? "",
                    Scope = scope!,
                    Kind = kind!,
                    Agent = RouteArgument(attribute, "Agent")?.Value is true,
                }
            );
        }

        private static TypedConstant? RouteArgument(AttributeData attribute, string name)
        {
            foreach (var argument in attribute.NamedArguments)
                if (argument.Key == name)
                    return argument.Value;
            return null;
        }

        private static string? EnumMember(TypedConstant value) =>
            value.Kind == TypedConstantKind.Enum
                ? value
                    .Type!.GetMembers()
                    .OfType<IFieldSymbol>()
                    .FirstOrDefault(member => member.HasConstantValue && Equals(member.ConstantValue, value.Value))
                    ?.Name
                : null;

        private static bool RouteCancellation(ITypeSymbol type) =>
            type.ToDisplayString() == "System.Threading.CancellationToken";

        private static ITypeSymbol? RouteResult(ITypeSymbol type, out bool awaitResult)
        {
            awaitResult =
                type is INamedTypeSymbol named
                && named.ContainingNamespace.ToDisplayString() == "System.Threading.Tasks"
                && (named.Name == "Task" || named.Name == "ValueTask");
            if (awaitResult)
                return ((INamedTypeSymbol)type).TypeArguments.FirstOrDefault();
            return type.SpecialType == SpecialType.System_Void ? null : type;
        }

        private static bool RouteValueType(ITypeSymbol type)
        {
            if (
                type.TypeKind == TypeKind.Pointer
                || type.TypeKind == TypeKind.FunctionPointer
                || type.TypeKind == TypeKind.Delegate
                || type.TypeKind == TypeKind.TypeParameter
                || type.TypeKind == TypeKind.Dynamic
                || type.IsRefLikeType
            )
                return false;
            if (type is IArrayTypeSymbol array)
                return array.Rank == 1 && RouteValueType(array.ElementType);
            if (type is INamedTypeSymbol named)
            {
                if (named.ContainingNamespace.ToDisplayString() == "System.Threading.Tasks")
                    return false;
                return named.TypeArguments.All(RouteValueType);
            }
            return true;
        }

        private static void AppendRouteRegistrations(StringBuilder sb, EditorDeclarationScan scan)
        {
            for (int index = 0; index < scan.Routes.Count; index++)
            {
                var route = scan.Routes[index];
                var method = route.Method;
                var resultType = route.Result?.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat) ?? "object?";
                sb.Append("            table.Route<RouteArguments_").Append(index).Append(", ").Append(resultType);
                sb.Append(">(")
                    .Append(SymbolDisplay.FormatLiteral(route.Name, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(route.Description, true))
                    .Append(", global::Acacia.Editor.Routes.RouteScope.")
                    .Append(route.Scope)
                    .Append(", global::Acacia.Editor.Routes.RouteKind.")
                    .Append(route.Kind)
                    .Append(route.Agent ? ", true" : ", false")
                    .Append(", static ");
                if (route.Await)
                    sb.Append("async ");
                sb.Append("(args, cancellation) => { ");
                if (route.Result is not null)
                    sb.Append(
                        route.Await
                            ? "return await "
                            : "return new global::System.Threading.Tasks.ValueTask<" + resultType + ">("
                    );
                else if (route.Await)
                    sb.Append("await ");
                sb.Append(method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat))
                    .Append(".@")
                    .Append(method.Name)
                    .Append('(')
                    .Append(
                        string.Join(
                            ", ",
                            method.Parameters.Select(parameter =>
                                RouteCancellation(parameter.Type) ? "cancellation" : "args.@" + parameter.Name
                            )
                        )
                    )
                    .Append(')');
                if (route.Result is not null && !route.Await)
                    sb.Append(')');
                sb.Append("; ");
                if (route.Result is null)
                    sb.Append(
                        route.Await
                            ? "return (object?)null; "
                            : "return new global::System.Threading.Tasks.ValueTask<object?>((object?)null); "
                    );
                sb.Append("}, returnsVoid: ").Append(route.Result is null ? "true" : "false").AppendLine(");");
            }
        }

        private static void AppendRouteArguments(StringBuilder sb, EditorDeclarationScan scan)
        {
            for (int index = 0; index < scan.Routes.Count; index++)
            {
                sb.Append("        internal sealed class RouteArguments_").Append(index).AppendLine("\n        {");
                foreach (var parameter in scan.Routes[index].Method.Parameters)
                {
                    if (RouteCancellation(parameter.Type))
                        continue;
                    sb.AppendLine("            [global::System.Text.Json.Serialization.JsonRequired]");
                    sb.Append("            [global::System.Text.Json.Serialization.JsonPropertyName(")
                        .Append(SymbolDisplay.FormatLiteral(parameter.Name, true))
                        .AppendLine(")]");
                    var format = SymbolDisplayFormat.FullyQualifiedFormat.WithMiscellaneousOptions(
                        SymbolDisplayFormat.FullyQualifiedFormat.MiscellaneousOptions
                            | SymbolDisplayMiscellaneousOptions.IncludeNullableReferenceTypeModifier
                    );
                    sb.Append("            public ")
                        .Append(parameter.Type.ToDisplayString(format))
                        .Append(" @")
                        .Append(parameter.Name)
                        .AppendLine(" { get; set; } = default!;");
                }
                sb.AppendLine("        }");
            }
        }
    }
}
