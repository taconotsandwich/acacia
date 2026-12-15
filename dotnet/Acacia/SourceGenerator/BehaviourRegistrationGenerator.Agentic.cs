using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private sealed class AgenticToolModel
        {
            public IMethodSymbol Method = null!;
            public string Name = "";
            public string Description = "";
            public string Kind = "Mutation";
            public bool Await;
            public ITypeSymbol? Result;
        }

        private static void AddAgenticTool(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            AttributeData attribute
        )
        {
            var name = attribute.ConstructorArguments.FirstOrDefault().Value as string;
            var result = AgenticResult(method.ReturnType, out var awaitResult);
            string? error = null;
            if (!EditorDeclarationValidation.IsValidAgenticToolName(name))
                error = "AgenticTool requires a name of 1–160 ASCII letters, digits, dots, underscores or hyphens.";
            else if (scan.AgenticTools.Any(tool => tool.Name == name))
                error = $"An AgenticTool already declares '{name}'.";
            else if (
                !method.IsStatic
                || method.IsGenericMethod
                || (method.IsAsync && !awaitResult)
                || method.ReturnsByRef
                || method.ReturnsByRefReadonly
                || IsInGenericType(method.ContainingType)
                || !compilation.IsSymbolAccessibleWithin(method, compilation.Assembly)
            )
                error = "AgenticTool requires an accessible static, non-generic method; async void is unsupported.";
            else if (
                method.Parameters.Any(parameter =>
                    parameter.RefKind != RefKind.None
                    || parameter.IsParams
                    || parameter.HasExplicitDefaultValue
                    || (!AgenticCancellation(parameter.Type) && !AgenticValueType(parameter.Type))
                )
                || method.Parameters.Count(parameter => AgenticCancellation(parameter.Type)) > 1
                || (result is not null && !AgenticValueType(result))
            )
                error =
                    "AgenticTool requires owned JSON arguments and results and at most one injected CancellationToken; "
                    + "ref, out, params, optional parameters and delegates are unsupported.";
            var kind = attribute.NamedArguments.FirstOrDefault(pair => pair.Key == "Kind").Value.Value;
            if (kind is int kindValue && kindValue != 0 && kindValue != 1)
                error = "Unknown AgenticToolKind.";
            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return;
            }
            scan.AgenticTools.Add(
                new AgenticToolModel
                {
                    Method = method,
                    Name = name!,
                    Await = awaitResult,
                    Result = result,
                    Description =
                        attribute.NamedArguments.FirstOrDefault(pair => pair.Key == "Description").Value.Value as string
                        ?? "",
                    Kind = kind is int value && value == 1 ? "Query" : "Mutation",
                }
            );
        }

        private static bool AgenticCancellation(ITypeSymbol type) =>
            type.ToDisplayString() == "System.Threading.CancellationToken";

        private static ITypeSymbol? AgenticResult(ITypeSymbol type, out bool awaitResult)
        {
            awaitResult =
                type is INamedTypeSymbol named
                && named.ContainingNamespace.ToDisplayString() == "System.Threading.Tasks"
                && (named.Name == "Task" || named.Name == "ValueTask");
            if (awaitResult)
                return ((INamedTypeSymbol)type).TypeArguments.FirstOrDefault();
            return type.SpecialType == SpecialType.System_Void ? null : type;
        }

        private static bool AgenticValueType(ITypeSymbol type)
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
                return array.Rank == 1 && AgenticValueType(array.ElementType);
            if (type is INamedTypeSymbol named)
            {
                if (named.ContainingNamespace.ToDisplayString() == "System.Threading.Tasks")
                    return false;
                return named.TypeArguments.All(AgenticValueType);
            }
            return true;
        }

        private static void AppendAgenticRegistrations(StringBuilder sb, EditorDeclarationScan scan)
        {
            for (int index = 0; index < scan.AgenticTools.Count; index++)
            {
                var tool = scan.AgenticTools[index];
                var method = tool.Method;
                var resultType = tool.Result?.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat) ?? "object?";
                sb.Append("            table.AgenticTool<AgenticArguments_")
                    .Append(index)
                    .Append(", ")
                    .Append(resultType);
                sb.Append(">(")
                    .Append(SymbolDisplay.FormatLiteral(tool.Name, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(tool.Description, true))
                    .Append(", global::Acacia.Editor.Agentic.AgenticToolKind.")
                    .Append(tool.Kind)
                    .Append(", static ");
                if (tool.Await)
                    sb.Append("async ");
                sb.Append("(args, cancellation) => { ");
                if (tool.Result is not null)
                    sb.Append(
                        tool.Await
                            ? "return await "
                            : "return new global::System.Threading.Tasks.ValueTask<" + resultType + ">("
                    );
                else if (tool.Await)
                    sb.Append("await ");
                sb.Append(method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat))
                    .Append(".@")
                    .Append(method.Name)
                    .Append('(')
                    .Append(
                        string.Join(
                            ", ",
                            method.Parameters.Select(parameter =>
                                AgenticCancellation(parameter.Type) ? "cancellation" : "args.@" + parameter.Name
                            )
                        )
                    )
                    .Append(')');
                if (tool.Result is not null && !tool.Await)
                    sb.Append(')');
                sb.Append("; ");
                if (tool.Result is null)
                    sb.Append(
                        tool.Await
                            ? "return (object?)null; "
                            : "return new global::System.Threading.Tasks.ValueTask<object?>((object?)null); "
                    );
                sb.Append("}, returnsVoid: ").Append(tool.Result is null ? "true" : "false").AppendLine(");");
            }
        }

        private static void AppendAgenticArguments(StringBuilder sb, EditorDeclarationScan scan)
        {
            for (int index = 0; index < scan.AgenticTools.Count; index++)
            {
                sb.Append("        internal sealed class AgenticArguments_").Append(index).AppendLine("\n        {");
                foreach (var parameter in scan.AgenticTools[index].Method.Parameters)
                {
                    if (AgenticCancellation(parameter.Type))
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
