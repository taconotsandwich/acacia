using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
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
        }

        private static void AddAgenticTool(Compilation compilation, EditorDeclarationScan scan, IMethodSymbol method, AttributeData attribute)
        {
            var name = attribute.ConstructorArguments.FirstOrDefault().Value as string;
            string? error = null;
            if (string.IsNullOrEmpty(name) || name!.Length > 160 || name.Any(c => !(c >= 'a' && c <= 'z') && !(c >= 'A' && c <= 'Z') && !(c >= '0' && c <= '9') && c != '.' && c != '_' && c != '-'))
                error = "AgenticTool requires a name of 1–160 ASCII letters, digits, dots, underscores or hyphens.";
            else if (scan.AgenticTools.Any(tool => tool.Name == name))
                error = $"An AgenticTool already declares '{name}'.";
            else if (!method.IsStatic || method.IsGenericMethod || method.IsAsync || method.ReturnsByRef || method.ReturnsByRefReadonly || IsInGenericType(method.ContainingType)
                || !compilation.IsSymbolAccessibleWithin(method, compilation.Assembly))
                error = "AgenticTool requires an accessible static, synchronous, non-generic method.";
            else if (method.Parameters.Any(parameter => parameter.RefKind != RefKind.None || parameter.IsParams || parameter.HasExplicitDefaultValue || !AgenticValueType(parameter.Type))
                || (!method.ReturnsVoid && !AgenticValueType(method.ReturnType)))
                error = "AgenticTool requires owned JSON arguments and results; ref, out, params, optional parameters, tasks and delegates are unsupported.";
            var kind = attribute.NamedArguments.FirstOrDefault(pair => pair.Key == "Kind").Value.Value;
            if (kind is int kindValue && kindValue != 0 && kindValue != 1)
                error = "Unknown AgenticToolKind.";
            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return;
            }
            scan.AgenticTools.Add(new AgenticToolModel { Method = method, Name = name!,
                Description = attribute.NamedArguments.FirstOrDefault(pair => pair.Key == "Description").Value.Value as string ?? "",
                Kind = kind is int value && value == 1 ? "Query" : "Mutation" });
        }

        private static bool AgenticValueType(ITypeSymbol type)
        {
            if (type.TypeKind == TypeKind.Pointer || type.TypeKind == TypeKind.FunctionPointer || type.TypeKind == TypeKind.Delegate
                || type.TypeKind == TypeKind.TypeParameter || type.TypeKind == TypeKind.Dynamic || type.IsRefLikeType)
                return false;
            if (type is IArrayTypeSymbol array) return array.Rank == 1 && AgenticValueType(array.ElementType);
            if (type is INamedTypeSymbol named)
            {
                if (named.ContainingNamespace.ToDisplayString() == "System.Threading.Tasks") return false;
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
                sb.Append("            table.").Append(method.ReturnsVoid ? "AgenticAction" : "AgenticTool").Append("<AgenticArguments_").Append(index);
                if (!method.ReturnsVoid) sb.Append(", ").Append(method.ReturnType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat));
                sb.Append(">(").Append(SymbolDisplay.FormatLiteral(tool.Name, true)).Append(", ").Append(SymbolDisplay.FormatLiteral(tool.Description, true))
                    .Append(", global::Acacia.Editor.Agentic.AgenticToolKind.").Append(tool.Kind).Append(", static args => ")
                    .Append(method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)).Append(".@").Append(method.Name).Append('(')
                    .Append(string.Join(", ", method.Parameters.Select(parameter => "args.@" + parameter.Name))).AppendLine("));");
            }
        }

        private static void AppendAgenticArguments(StringBuilder sb, EditorDeclarationScan scan)
        {
            for (int index = 0; index < scan.AgenticTools.Count; index++)
            {
                sb.Append("        internal sealed class AgenticArguments_").Append(index).AppendLine("\n        {");
                foreach (var parameter in scan.AgenticTools[index].Method.Parameters)
                {
                    sb.AppendLine("            [global::System.Text.Json.Serialization.JsonRequired]");
                    sb.Append("            [global::System.Text.Json.Serialization.JsonPropertyName(").Append(SymbolDisplay.FormatLiteral(parameter.Name, true)).AppendLine(")]");
                    var format = SymbolDisplayFormat.FullyQualifiedFormat.WithMiscellaneousOptions(SymbolDisplayFormat.FullyQualifiedFormat.MiscellaneousOptions | SymbolDisplayMiscellaneousOptions.IncludeNullableReferenceTypeModifier);
                    sb.Append("            public ").Append(parameter.Type.ToDisplayString(format)).Append(" @").Append(parameter.Name).AppendLine(" { get; set; } = default!;");
                }
                sb.AppendLine("        }");
            }
        }
    }
}
