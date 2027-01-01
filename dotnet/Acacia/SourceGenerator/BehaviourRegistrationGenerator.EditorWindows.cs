using System;
using System.Collections.Generic;
using System.Globalization;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorWindowsNamespace = EditorNamespace + ".Windows";
        private static readonly string[] EditorDockAreas = { "Left", "Right", "Top", "Bottom", "Center", "Floating" };
        private static readonly string[] EditorWindowPolicies = { "Single", "Multiple" };

        private static bool OverridesWindowUpdate(INamedTypeSymbol type, INamedTypeSymbol windowBase)
        {
            for (
                INamedTypeSymbol? current = type;
                current is not null && !SymbolEqualityComparer.Default.Equals(current, windowBase);
                current = current.BaseType
            )
            {
                foreach (IMethodSymbol method in current.GetMembers("OnUpdate").OfType<IMethodSymbol>())
                {
                    if (method.IsAbstract)
                        continue;
                    for (
                        IMethodSymbol? overridden = method.OverriddenMethod;
                        overridden is not null;
                        overridden = overridden.OverriddenMethod
                    )
                    {
                        if (SymbolEqualityComparer.Default.Equals(overridden.ContainingType, windowBase))
                            return true;
                    }
                }
            }
            return false;
        }

        private static string? DeclaredWindowDescriptor(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> ids,
            INamedTypeSymbol type,
            INamedTypeSymbol? windowBase
        )
        {
            AttributeData? attribute = EditorClassAttribute(type, "EditorWindowAttribute", EditorWindowsNamespace);
            if (attribute is null)
                return null;

            string name = type.ToDisplayString();
            string? id =
                attribute.ConstructorArguments.Length == 1 ? attribute.ConstructorArguments[0].Value as string : null;
            string? error = EditorClassDeclarationError(
                compilation,
                type,
                windowBase,
                "[EditorWindow] class",
                EditorWindowsNamespace + ".EditorWindow"
            );
            if (error is null && EditorDeclarationValidation.EditorIdError(id, "window id") is string idError)
                error = $"[EditorWindow] class '{name}': {idError}";
            if (error is null && !ids.Add(id!))
                error = $"[EditorWindow] class '{name}': window id '{id}' is already declared in this assembly.";

            string displayName = type.Name;
            string category = "General";
            string? dock = "Right";
            string? instances = "Single";
            string opens = "";
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (
                    argument.Key == "DisplayName"
                    && argument.Value.Value is string value
                    && !string.IsNullOrWhiteSpace(value)
                )
                    displayName = value;
                else if (argument.Key == "Category" && argument.Value.Value is string group)
                    category = group;
                else if (argument.Key == "Dock" && argument.Value.Value is int area)
                    dock = area >= 0 && area < EditorDockAreas.Length ? EditorDockAreas[area] : null;
                else if (argument.Key == "Instances" && argument.Value.Value is int policy)
                    instances =
                        policy >= 0 && policy < EditorWindowPolicies.Length ? EditorWindowPolicies[policy] : null;
                else if (argument.Key == "Opens" && argument.Value.Kind == TypedConstantKind.Array)
                {
                    foreach (TypedConstant entry in argument.Value.Values)
                    {
                        string? literal = WindowOpensLiteral(entry.Value as string);
                        if (literal is null)
                            error ??=
                                $"[EditorWindow] class '{name}': Opens entry '{entry.Value}' must be \"DataType|"
                                + "extension|order\", with a data type, an extension without its dot and a whole "
                                + "order.";
                        else
                            opens += (opens.Length == 0 ? "" : ", ") + literal;
                    }
                }
            }

            if (error is null && dock is null)
                error = $"[EditorWindow] class '{name}': the dock area must be a DockArea member.";
            if (error is null && instances is null)
                error = $"[EditorWindow] class '{name}': Instances must be Single or Multiple.";
            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return null;
            }

            return "new global::"
                + EditorWindowsNamespace
                + ".EditorWindowDescriptor("
                + SymbolDisplay.FormatLiteral(id!, true)
                + ", "
                + SymbolDisplay.FormatLiteral(displayName, true)
                + ", "
                + SymbolDisplay.FormatLiteral(category, true)
                + ", global::"
                + EditorWindowsNamespace
                + ".DockArea."
                + dock
                + ", global::"
                + EditorWindowsNamespace
                + ".EditorWindowInstances."
                + instances
                + (
                    opens.Length == 0
                        ? ""
                        : ", new global::" + EditorWindowsNamespace + ".EditorWindowOpens[] { " + opens + " }"
                )
                + ")";
        }

        // One "DataType|extension|order" entry of EditorWindowAttribute.Opens as
        // a constructor call, or null when it does not read as one.
        private static string? WindowOpensLiteral(string? entry)
        {
            string[] parts = (entry ?? "").Split('|');
            if (
                parts.Length != 3
                || string.IsNullOrWhiteSpace(parts[0])
                || parts[1].Length == 0
                || parts[1].StartsWith(".", StringComparison.Ordinal)
                || parts[1].IndexOfAny(new[] { ' ', '\t', '/', '\\' }) >= 0
                || !int.TryParse(parts[2], NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out int order)
            )
                return null;
            return "new global::"
                + EditorWindowsNamespace
                + ".EditorWindowOpens("
                + SymbolDisplay.FormatLiteral(parts[0], true)
                + ", "
                + SymbolDisplay.FormatLiteral(parts[1], true)
                + ", "
                + order.ToString(CultureInfo.InvariantCulture)
                + ")";
        }
    }
}
