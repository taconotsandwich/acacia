using System;
using System.Collections.Generic;
using System.Linq;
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
            for (INamedTypeSymbol? current = type;
                 current is not null && !SymbolEqualityComparer.Default.Equals(current, windowBase);
                 current = current.BaseType)
            {
                foreach (IMethodSymbol method in current.GetMembers("OnUpdate").OfType<IMethodSymbol>())
                {
                    if (method.IsAbstract)
                        continue;
                    for (IMethodSymbol? overridden = method.OverriddenMethod;
                         overridden is not null;
                         overridden = overridden.OverriddenMethod)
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
            INamedTypeSymbol? windowBase)
        {
            AttributeData? attribute = EditorClassAttribute(type, "EditorWindowAttribute", EditorNamespace);
            if (attribute is null)
                return null;

            string name = type.ToDisplayString();
            string? id = attribute.ConstructorArguments.Length == 1
                ? attribute.ConstructorArguments[0].Value as string
                : null;
            string? error = EditorClassDeclarationError(
                compilation, type, windowBase, "[EditorWindow] class", EditorWindowsNamespace + ".EditorWindow");
            if (error is null && EditorIdError(id, "window id") is string idError)
                error = $"[EditorWindow] class '{name}': {idError}";
            if (error is null && !ids.Add(id!))
                error = $"[EditorWindow] class '{name}': window id '{id}' is already declared in this assembly.";

            string title = type.Name;
            string category = "General";
            string? dock = "Right";
            string? instances = "Single";
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (argument.Key == "Title" && argument.Value.Value is string value && !string.IsNullOrWhiteSpace(value))
                    title = value;
                else if (argument.Key == "Category" && argument.Value.Value is string group)
                    category = group;
                else if (argument.Key == "Dock" && argument.Value.Value is int area)
                    dock = area >= 0 && area < EditorDockAreas.Length ? EditorDockAreas[area] : null;
                else if (argument.Key == "Instances" && argument.Value.Value is int policy)
                    instances = policy >= 0 && policy < EditorWindowPolicies.Length ? EditorWindowPolicies[policy] : null;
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

            return "new global::" + EditorWindowsNamespace + ".EditorWindowDescriptor("
                + SymbolDisplay.FormatLiteral(id!, true) + ", "
                + SymbolDisplay.FormatLiteral(title, true) + ", "
                + SymbolDisplay.FormatLiteral(category, true) + ", global::"
                + EditorWindowsNamespace + ".DockArea." + dock + ", global::"
                + EditorWindowsNamespace + ".EditorWindowInstances." + instances + ")";
        }
    }
}
