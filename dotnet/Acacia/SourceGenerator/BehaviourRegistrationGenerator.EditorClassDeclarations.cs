// The editor extensions a class declares with a class attribute: viewport
// overlays. Each one is listed in EditorDeclarations.g.cs with a factory, so
// the editor knows the class without scanning the assembly.

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorViewportsNamespace = EditorNamespace + ".Viewports";

        private sealed class EditorOverlayModel
        {
            public EditorOverlayModel(string id, string title, bool defaultDisplay, string codeName)
            {
                Id = id;
                Title = title;
                DefaultDisplay = defaultDisplay;
                CodeName = codeName;
            }

            public string Id { get; }
            public string Title { get; }
            public bool DefaultDisplay { get; }
            public string CodeName { get; }
        }

        private static void AddEditorOverlay(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> overlayIds,
            INamedTypeSymbol? overlayBase,
            INamedTypeSymbol type)
        {
            AttributeData? attribute = type.GetAttributes().FirstOrDefault(candidate =>
                candidate.AttributeClass is { Name: "OverlayAttribute" } attributeClass
                && attributeClass.ContainingNamespace?.ToDisplayString() == EditorViewportsNamespace);
            if (attribute is null)
                return;

            string name = type.ToDisplayString();
            string? id = attribute.ConstructorArguments.Length == 1
                ? attribute.ConstructorArguments[0].Value as string
                : null;
            string? error = null;
            if (overlayBase is null || !InheritsFrom(type, overlayBase))
                error = $"[Overlay] class '{name}' must inherit Acacia.Editor.Viewports.EditorOverlay.";
            else if (type.IsAbstract)
                error = $"[Overlay] class '{name}' must not be abstract.";
            else
                error = EditorClassError(compilation, type, "[Overlay] class");

            if (error is null && EditorIdError(id, "overlay id") is string idError)
                error = $"[Overlay] class '{name}': {idError}";
            if (error is null && !overlayIds.Add(id!))
                error = $"[Overlay] class '{name}': overlay id '{id}' is already declared in this assembly.";
            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return;
            }

            string title = type.Name;
            bool defaultDisplay = false;
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (argument.Key == "Title" && argument.Value.Value is string value && !string.IsNullOrWhiteSpace(value))
                    title = value;
                else if (argument.Key == "DefaultDisplay" && argument.Value.Value is bool display)
                    defaultDisplay = display;
            }

            scan.Overlays.Add(new EditorOverlayModel(
                id!,
                title,
                defaultDisplay,
                type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)));
        }

        // Why the generated table cannot create `type` with `new T()`, or null.
        private static string? EditorClassError(Compilation compilation, INamedTypeSymbol type, string label)
        {
            string name = type.ToDisplayString();
            if (IsInGenericType(type))
                return $"{label} '{name}' must not be generic.";
            if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                return $"{label} '{name}' must be visible to its assembly; it cannot be a private or protected nested type.";
            if (!type.InstanceConstructors.Any(ctor =>
                    ctor.Parameters.Length == 0 && compilation.IsSymbolAccessibleWithin(ctor, compilation.Assembly)))
                return $"{label} '{name}' must have a public or internal parameterless constructor.";
            return null;
        }

        private static string? EditorIdError(string? id, string label)
        {
            if (id is null || string.IsNullOrWhiteSpace(id))
                return $"the {label} must not be empty.";
            if (id.Trim() != id)
                return $"{label} '{id}' must not have leading or trailing whitespace.";
            return null;
        }

        private static void AppendEditorOverlays(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorOverlayModel overlay in scan.Overlays)
            {
                sb.Append("            table.Overlay<").Append(overlay.CodeName).Append(">(")
                    .Append(SymbolDisplay.FormatLiteral(overlay.Id, true)).Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(overlay.Title, true)).Append(", ")
                    .Append(overlay.DefaultDisplay ? "true" : "false")
                    .Append(", static () => new ").Append(overlay.CodeName).AppendLine("());");
            }
        }
    }
}
