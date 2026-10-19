// The editor extensions a class declares with a class attribute: viewport
// overlays and settings pages. Each one is listed in EditorDeclarations.g.cs
// with a factory, so the editor knows the class without scanning the assembly.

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
        private const string EditorSettingsNamespace = EditorNamespace + ".Settings";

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

        private sealed class EditorSettingsPageModel
        {
            public EditorSettingsPageModel(string path, string scope, string[] keywords, string codeName)
            {
                Path = path;
                Scope = scope;
                Keywords = keywords;
                CodeName = codeName;
            }

            public string Path { get; }
            public string Scope { get; }
            public string[] Keywords { get; }
            public string CodeName { get; }
        }

        // The SettingsScope members, in declaration order.
        private static readonly string[] EditorSettingsScopes = { "Project", "User" };

        private static void AddEditorOverlay(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> overlayIds,
            INamedTypeSymbol? overlayBase,
            INamedTypeSymbol type)
        {
            AttributeData? attribute = EditorClassAttribute(type, "OverlayAttribute", EditorViewportsNamespace);
            if (attribute is null)
                return;

            string name = type.ToDisplayString();
            string? id = attribute.ConstructorArguments.Length == 1
                ? attribute.ConstructorArguments[0].Value as string
                : null;
            string? error = EditorClassDeclarationError(
                compilation,
                type,
                overlayBase,
                "[Overlay] class",
                EditorViewportsNamespace + ".EditorOverlay");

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

        private static void AddEditorSettingsPage(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> settingsPaths,
            INamedTypeSymbol? pageBase,
            INamedTypeSymbol type)
        {
            AttributeData? attribute = EditorClassAttribute(type, "SettingsPageAttribute", EditorSettingsNamespace);
            if (attribute is null)
                return;

            string name = type.ToDisplayString();
            string? path = attribute.ConstructorArguments.Length == 1
                ? attribute.ConstructorArguments[0].Value as string
                : null;
            string? scope = EditorSettingsScopes[0];
            var keywords = new List<string>();
            string? error = EditorClassDeclarationError(
                compilation,
                type,
                pageBase,
                "[SettingsPage] class",
                EditorSettingsNamespace + ".SettingsPage");
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (argument.Key == "Scope" && argument.Value.Value is int index)
                {
                    scope = index >= 0 && index < EditorSettingsScopes.Length ? EditorSettingsScopes[index] : null;
                }
                else if (argument.Key == "Keywords" && argument.Value.Kind == TypedConstantKind.Array)
                {
                    foreach (TypedConstant keyword in argument.Value.Values)
                    {
                        if (keyword.Value is not string value || string.IsNullOrWhiteSpace(value))
                            error ??= $"[SettingsPage] class '{name}': a keyword must not be empty.";
                        else
                            keywords.Add(value);
                    }
                }
            }

            if (error is null && EditorSettingsPathError(path) is string pathError)
                error = $"[SettingsPage] class '{name}': {pathError}";
            if (error is null && scope is null)
                error = $"[SettingsPage] class '{name}': the scope must be SettingsScope.Project or SettingsScope.User.";
            if (error is null && !settingsPaths.Add(path!))
                error = $"[SettingsPage] class '{name}': settings path '{path}' is already declared in this assembly.";
            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return;
            }

            scan.SettingsPages.Add(new EditorSettingsPageModel(
                path!,
                scope!,
                keywords.ToArray(),
                type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)));
        }

        private static AttributeData? EditorClassAttribute(INamedTypeSymbol type, string name, string ns) =>
            type.GetAttributes().FirstOrDefault(candidate =>
                candidate.AttributeClass is { } attributeClass
                && attributeClass.Name == name
                && attributeClass.ContainingNamespace?.ToDisplayString() == ns);

        // Why `type` cannot be declared as a `baseName` subclass the table
        // creates, or null.
        private static string? EditorClassDeclarationError(
            Compilation compilation,
            INamedTypeSymbol type,
            INamedTypeSymbol? baseType,
            string label,
            string baseName)
        {
            string name = type.ToDisplayString();
            if (baseType is null || !InheritsFrom(type, baseType))
                return $"{label} '{name}' must inherit {baseName}.";
            if (type.IsAbstract)
                return $"{label} '{name}' must not be abstract.";
            return EditorClassError(compilation, type, label);
        }

        private static string? EditorSettingsPathError(string? path)
        {
            if (path is null || string.IsNullOrWhiteSpace(path))
                return "the settings path must not be empty.";
            if (path.Trim() != path)
                return $"settings path '{path}' must not have leading or trailing whitespace.";
            if (path.Split('/').Any(segment => string.IsNullOrWhiteSpace(segment)))
                return $"settings path '{path}' must not contain empty segments.";
            return null;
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

        private static void AppendEditorSettingsPages(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorSettingsPageModel page in scan.SettingsPages)
            {
                string keywords = string.Join(
                    ", ",
                    page.Keywords.Select(keyword => SymbolDisplay.FormatLiteral(keyword, true)));
                sb.Append("            table.SettingsPage<").Append(page.CodeName).Append(">(")
                    .Append(SymbolDisplay.FormatLiteral(page.Path, true)).Append(", ")
                    .Append("global::").Append(EditorSettingsNamespace).Append(".SettingsScope.").Append(page.Scope)
                    .Append(", new string[] {").Append(keywords.Length == 0 ? "" : " " + keywords + " ")
                    .Append("}, static () => new ").Append(page.CodeName).AppendLine("());");
            }
        }
    }
}
