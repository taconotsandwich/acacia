// Lists the [EditorTool] classes of an editor assembly in its declaration
// table, with the descriptor the toolbar shows and a delegate that creates
// the tool, so the editor learns its tools without running their code.

using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorAuthoringNamespace = EditorNamespace + ".Authoring";

        // EditorTargetDimensions.General | D2 | D3.
        private const int AllEditorTargetDimensions = 7;

        private sealed class EditorToolModel : EditorDeclarationModel
        {
            public EditorToolModel(
                string id,
                string displayName,
                int dimensions,
                string icon,
                int order,
                string? componentTarget,
                string codeName
            )
            {
                Id = id;
                DisplayName = displayName;
                Dimensions = dimensions;
                Icon = icon;
                Order = order;
                ComponentTarget = componentTarget;
                CodeName = codeName;
            }

            public string Id { get; }
            public string DisplayName { get; }
            public int Dimensions { get; }
            public string Icon { get; }
            public int Order { get; }
            public string? ComponentTarget { get; }
            public string CodeName { get; }
        }

        private static void AddEditorTool(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> toolIds,
            INamedTypeSymbol type,
            INamedTypeSymbol toolBase
        )
        {
            AttributeData? attribute = type.GetAttributes()
                .FirstOrDefault(candidate =>
                    candidate.AttributeClass?.Name == "EditorToolAttribute"
                    && candidate.AttributeClass.ContainingNamespace?.ToDisplayString() == EditorAuthoringNamespace
                );
            if (attribute is null)
                return;

            string label = $"[EditorTool] on '{type.ToDisplayString()}'";
            string? error = EditorToolTypeError(compilation, type, toolBase);
            string? id =
                attribute.ConstructorArguments.Length == 1 ? attribute.ConstructorArguments[0].Value as string : null;
            if (error is null)
                error = EditorDeclarationValidation.EditorToolIdError(id);

            string displayName = type.Name;
            string icon = string.Empty;
            int order = 0;
            int dimensions = AllEditorTargetDimensions;
            string? componentTarget = null;
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                switch (argument.Key)
                {
                    case "DisplayName" when argument.Value.Value is string value:
                        displayName = value;
                        break;
                    case "Icon" when argument.Value.Value is string value:
                        icon = value;
                        break;
                    case "Order" when argument.Value.Value is int value:
                        order = value;
                        break;
                    case "Dimensions" when argument.Value.Value is int value:
                        dimensions = value;
                        break;
                    case "ComponentTarget" when argument.Value.Value is INamedTypeSymbol target:
                        if (GeneratorTypes.InheritsFrom(target, "Component") && !target.IsAbstract)
                            componentTarget = DescriptorKeyForComponentType(target);
                        else if (error is null)
                            error =
                                $"component target '{target.ToDisplayString()}' must be a component class that is not "
                                + "abstract.";
                        break;
                }
            }

            if (error is null && string.IsNullOrWhiteSpace(displayName))
                error = "the tool's DisplayName must not be empty.";
            if (error is null && (dimensions == 0 || (dimensions & ~AllEditorTargetDimensions) != 0))
                error = "the tool dimensions must displayName General, D2 or D3.";
            if (error is null && icon.Length == 0)
                error = "the tool needs an Icon, a project asset path such as assets/icons/tool.png.";
            bool builtinIcon =
                SymbolEqualityComparer.Default.Equals(compilation.Assembly, toolBase.ContainingAssembly)
                && Acacia.Shared.EditorToolIcon.IsBuiltin(icon);
            if (
                error is null
                && !builtinIcon
                && EditorDeclarationValidation.ProjectAssetPathError(icon) is string iconError
            )
            {
                error = $"icon '{icon}' is not a project asset path: {iconError}.";
            }
            if (error is null && !toolIds.Add(id!))
                error = $"editor tool id '{id}' is already declared in this assembly.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, $"{label}: {error}");
                return;
            }

            scan.Tools.Add(
                scan.Owned(
                    new EditorToolModel(
                        id!,
                        displayName,
                        dimensions,
                        icon,
                        order,
                        componentTarget,
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    ),
                    type
                )
            );
        }

        // Why the generated code cannot create `type` as a tool, or null.
        private static string? EditorToolTypeError(
            Compilation compilation,
            INamedTypeSymbol type,
            INamedTypeSymbol toolBase
        )
        {
            if (!InheritsFrom(type, toolBase))
                return "the class must derive from Acacia.Editor.Authoring.EditorTool.";
            if (type.IsAbstract)
                return "the class must not be abstract.";
            if (IsInGenericType(type))
                return "the class must not be generic or declared in a generic type.";
            if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                return "the class must be visible to its assembly; it cannot be a private or protected nested type.";
            bool creatable = GeneratorTypes.HasCallableParameterlessConstructor(type, compilation);
            return creatable ? null : "the class must have a parameterless constructor its assembly can call.";
        }

        private static string ComponentTypeRefLiteral(string? key) =>
            key is null
                ? "null"
                : "new global::Acacia.Editor.ComponentTypeRef("
                    + SymbolDisplay.FormatLiteral(key, true)
                    + ", "
                    + SymbolDisplay.FormatLiteral(key, true)
                    + ")";

        private static void AppendEditorTools(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorToolModel tool in scan.Tools)
            {
                sb.Append(TableCall(tool))
                    .Append("Tool(new global::Acacia.Editor.Authoring.EditorToolDescriptor(")
                    .Append(SymbolDisplay.FormatLiteral(tool.Id, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(tool.DisplayName, true))
                    .Append(", ")
                    .Append("(global::Acacia.Editor.Authoring.EditorTargetDimensions)")
                    .Append(tool.Dimensions.ToString(CultureInfo.InvariantCulture))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(tool.Icon, true))
                    .Append(", ")
                    .Append(tool.Order.ToString(CultureInfo.InvariantCulture))
                    .Append(", ")
                    .Append(ComponentTypeRefLiteral(tool.ComponentTarget))
                    .Append("), static () => new ")
                    .Append(tool.CodeName)
                    .AppendLine("());");
            }
        }
    }
}
