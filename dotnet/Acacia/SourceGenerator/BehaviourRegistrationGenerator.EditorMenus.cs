// The menu side of an assembly's editor declarations: [MenuItem] methods,
// their [MenuItem(Validate = true)] validators and [Shortcut] methods, as
// the EditorDeclarations.g.cs table lists them.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private sealed class EditorMenuItemModel : EditorDeclarationModel
        {
            public EditorMenuItemModel(
                string path,
                int order,
                string? shortcut,
                string run,
                string[] extensions,
                string? assetHandler
            )
            {
                Path = path;
                Order = order;
                Shortcut = shortcut;
                Run = run;
                Extensions = extensions;
                AssetHandler = assetHandler;
            }

            public string Path { get; }
            public int Order { get; }
            public string? Shortcut { get; }
            public string Run { get; }
            public string[] Extensions { get; }
            public string? AssetHandler { get; }
        }

        private sealed class EditorMenuValidatorModel : EditorDeclarationModel
        {
            public EditorMenuValidatorModel(string path, string validate)
            {
                Path = path;
                Validate = validate;
            }

            public string Path { get; }
            public string Validate { get; }
        }

        // A [Shortcut] method: its command id, the method name the command is
        // shown by, the chord, and the window type it is limited to, if any.
        private sealed class EditorShortcutModel : EditorDeclarationModel
        {
            public EditorShortcutModel(string id, string methodName, string chord, string? contextCode, string run)
            {
                Id = id;
                MethodName = methodName;
                Chord = chord;
                ContextCode = contextCode;
                Run = run;
            }

            public string Id { get; }
            public string MethodName { get; }
            public string Chord { get; }
            public string? ContextCode { get; }
            public string Run { get; }
        }

        // What the menu declarations of one assembly have seen so far: the item
        // paths and shortcut ids, to find duplicates, and the validators, which
        // are matched to their items once every type is scanned.
        private sealed class EditorMenuScan
        {
            public readonly HashSet<string> Paths = new HashSet<string>(StringComparer.Ordinal);
            public readonly HashSet<string> ShortcutIds = new HashSet<string>(StringComparer.Ordinal);
            public readonly List<KeyValuePair<IMethodSymbol, EditorMenuValidatorModel>> Validators =
                new List<KeyValuePair<IMethodSymbol, EditorMenuValidatorModel>>();
        }

        private static void AddEditorMenuItem(
            Compilation compilation,
            EditorDeclarationScan scan,
            EditorMenuScan menus,
            IMethodSymbol method,
            AttributeData attribute
        )
        {
            const string label = "[MenuItem]";
            bool validate = NamedArgument(attribute, "Validate") is true;
            string? shortcut = NamedArgument(attribute, "Shortcut") as string;
            bool hasExtensions = HasNonNullNamedArgument(attribute, "Extensions", out TypedConstant extensionsArgument);

            string? path =
                attribute.ConstructorArguments.Length == 1 ? attribute.ConstructorArguments[0].Value as string : null;
            string? pathError = EditorDeclarationValidation.EditorMenuPathError(path);
            if (pathError is not null)
            {
                ReportEditorDeclaration(scan, method, $"{label} on '{method.ToDisplayString()}': {pathError}");
                return;
            }

            if (validate)
            {
                if (shortcut is not null)
                {
                    ReportEditorDeclaration(
                        scan,
                        method,
                        $"{label} validator '{method.ToDisplayString()}' must not name a Shortcut; give it to the item "
                            + "it validates."
                    );
                    return;
                }

                if (hasExtensions)
                {
                    ReportEditorDeclaration(
                        scan,
                        method,
                        $"{label} validator '{method.ToDisplayString()}' must not name Extensions; give them to the "
                            + "item it validates."
                    );
                    return;
                }

                string? predicate = StaticDelegateExpression(
                    compilation,
                    scan,
                    method,
                    "[MenuItem(Validate = true)]",
                    predicate: true
                );
                if (predicate is null)
                    return;

                menus.Validators.Add(
                    new KeyValuePair<IMethodSymbol, EditorMenuValidatorModel>(
                        method,
                        scan.Owned(new EditorMenuValidatorModel(path!, predicate), method)
                    )
                );
                return;
            }

            bool isAssetMenu = path!.StartsWith("Assets/", StringComparison.Ordinal);
            if (hasExtensions && !isAssetMenu)
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{method.ToDisplayString()}': Extensions is only supported on Assets/ menu items."
                );
                return;
            }

            string[] extensions = Array.Empty<string>();
            if (hasExtensions && !TryReadMenuExtensions(scan, method, extensionsArgument, label, out extensions))
                return;

            string? run;
            string? assetHandler = null;
            if (isAssetMenu)
            {
                if (!TryBindAssetMenuMethod(compilation, scan, method, label, path!, out run, out assetHandler))
                    return;
            }
            else
            {
                run = StaticDelegateExpression(compilation, scan, method, label, predicate: false);
                if (run is null)
                    return;
            }

            if (shortcut is not null && string.IsNullOrWhiteSpace(shortcut))
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{method.ToDisplayString()}': the shortcut must not be empty."
                );
                return;
            }

            if (shortcut is not null && Acacia.Shared.EditorShortcutChord.Error(shortcut) is string shortcutError)
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{method.ToDisplayString()}': invalid shortcut '{shortcut}': {shortcutError}."
                );
                return;
            }

            if (!menus.Paths.Add(path!))
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{method.ToDisplayString()}': menu path '{path}' is already declared in this assembly."
                );
                return;
            }

            int order = NamedArgument(attribute, "Order") is int value ? value : 0;
            scan.MenuItems.Add(
                scan.Owned(new EditorMenuItemModel(path!, order, shortcut, run!, extensions, assetHandler), method)
            );
        }

        private static bool HasNonNullNamedArgument(AttributeData attribute, string name, out TypedConstant value)
        {
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (argument.Key == name)
                {
                    value = argument.Value;
                    return !argument.Value.IsNull;
                }
            }

            value = default;
            return false;
        }

        private static bool TryReadMenuExtensions(
            EditorDeclarationScan scan,
            IMethodSymbol method,
            TypedConstant argument,
            string label,
            out string[] extensions
        )
        {
            extensions = Array.Empty<string>();
            if (argument.Kind != TypedConstantKind.Array)
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{method.ToDisplayString()}': Extensions must be a string array."
                );
                return false;
            }

            var normalized = new List<string>(argument.Values.Length);
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (TypedConstant element in argument.Values)
            {
                string? raw = element.Value as string;
                if (!TryNormalizeExtensionToken(raw, out string bareLower))
                {
                    ReportEditorDeclaration(
                        scan,
                        method,
                        $"{label} on '{method.ToDisplayString()}': extension '{raw}' must be ASCII letters, digits, "
                            + "'-' or '_' after an optional leading '.'."
                    );
                    return false;
                }

                string value = "." + bareLower;
                if (!seen.Add(value))
                {
                    ReportEditorDeclaration(
                        scan,
                        method,
                        $"{label} on '{method.ToDisplayString()}': extension '{value}' is declared more than once."
                    );
                    return false;
                }

                normalized.Add(value);
            }

            normalized.Sort(StringComparer.Ordinal);
            extensions = normalized.ToArray();
            return true;
        }

        // Matches the importer extension rule (`acacia_asset::normalize_importer_extension`):
        // strip at most one leading '.', allow non-empty ASCII letters/digits/'-'/'_', lowercase.
        private static bool TryNormalizeExtensionToken(string? raw, out string bareLower)
        {
            bareLower = string.Empty;
            if (raw is null || raw.Length == 0)
                return false;
            string bare = raw.StartsWith(".", StringComparison.Ordinal) ? raw.Substring(1) : raw;
            if (bare.Length == 0)
                return false;
            for (int index = 0; index < bare.Length; index++)
            {
                char c = bare[index];
                bool asciiAlphaNum = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
                if (!asciiAlphaNum && c != '-' && c != '_')
                    return false;
            }

            bareLower = bare.ToLowerInvariant();
            return true;
        }

        private static bool TryBindAssetMenuMethod(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            string label,
            string path,
            out string? run,
            out string? assetHandler
        )
        {
            run = null;
            assetHandler = null;
            if (method.Parameters.Length == 0)
            {
                run = StaticDelegateExpression(compilation, scan, method, label, predicate: false);
                return run is not null;
            }

            string name = method.ToDisplayString();
            INamedTypeSymbol? contextType = compilation.GetTypeByMetadataName(
                EditorNamespace + ".Authoring.AssetActionContext"
            );
            bool validContextParam =
                method.Parameters.Length == 1
                && method.Parameters[0].RefKind == RefKind.None
                && contextType is not null
                && SymbolEqualityComparer.Default.Equals(method.Parameters[0].Type, contextType);
            string? error = null;
            if (!method.IsStatic || !method.ReturnsVoid || !validContextParam)
                error =
                    $"{label} method '{name}' must be static, return void and take either no parameters or a single "
                    + "Acacia.Editor.Authoring.AssetActionContext parameter.";
            else if (method.IsGenericMethod || IsInGenericType(method.ContainingType))
                error = $"{label} method '{name}' must not be generic or declared in a generic type.";
            else if (!compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly))
                error =
                    $"{label} method '{name}' must be declared in a type visible to its assembly; it cannot be in a "
                    + "private or protected nested type.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return false;
            }

            string type = method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            run =
                "global::Acacia.Editor.CompilerServices.EditorDeclarationTable.MissingAssetActionContext("
                + MenuCommandLiteral(path)
                + ")";
            assetHandler = compilation.IsSymbolAccessibleWithin(method, compilation.Assembly)
                ? "static context => " + type + "." + method.Name + "(context)"
                : "global::Acacia.Editor.CompilerServices.EditorDeclarationTable.StaticAssetAction(typeof("
                    + type
                    + "), "
                    + SymbolDisplay.FormatLiteral(method.Name, true)
                    + ")";
            return true;
        }

        private static void AddEditorShortcut(
            Compilation compilation,
            EditorDeclarationScan scan,
            EditorMenuScan menus,
            IMethodSymbol method,
            AttributeData attribute,
            INamedTypeSymbol? windowBase
        )
        {
            const string label = "[Shortcut]";
            string? run = StaticDelegateExpression(compilation, scan, method, label, predicate: false);
            if (run is null)
                return;

            string name = method.ToDisplayString();
            string? id =
                attribute.ConstructorArguments.Length == 2 ? attribute.ConstructorArguments[0].Value as string : null;
            string? chord =
                attribute.ConstructorArguments.Length == 2 ? attribute.ConstructorArguments[1].Value as string : null;
            if (string.IsNullOrWhiteSpace(id) || string.IsNullOrWhiteSpace(chord))
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{name}': the command id and the shortcut must not be empty."
                );
                return;
            }

            if (Acacia.Shared.EditorShortcutChord.Error(chord!) is string chordError)
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{name}': invalid shortcut '{chord}': {chordError}."
                );
                return;
            }

            string? contextCode = null;
            if (NamedArgument(attribute, "Context") is ITypeSymbol contextType)
            {
                if (
                    contextType is not INamedTypeSymbol context
                    || windowBase is null
                    || !InheritsFrom(context, windowBase)
                    || context.IsAbstract
                    || IsInGenericType(context)
                    || !compilation.IsSymbolAccessibleWithin(context, compilation.Assembly)
                )
                {
                    ReportEditorDeclaration(
                        scan,
                        method,
                        $"{label} on '{name}': Context '{contextType.ToDisplayString()}' must be a non-generic, non-"
                            + "abstract EditorWindow subclass visible to this assembly."
                    );
                    return;
                }

                contextCode = context.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            }

            if (!menus.ShortcutIds.Add(id!))
            {
                ReportEditorDeclaration(
                    scan,
                    method,
                    $"{label} on '{name}': command '{id}' is already declared in this assembly."
                );
                return;
            }

            scan.Shortcuts.Add(scan.Owned(new EditorShortcutModel(id!, method.Name, chord!, contextCode, run), method));
        }

        // Each validator to the item of its path; one with no such item, or a
        // second one for an item, is an error.
        private static void ResolveEditorMenuValidators(EditorDeclarationScan scan, EditorMenuScan menus)
        {
            var validated = new HashSet<string>(StringComparer.Ordinal);
            foreach (KeyValuePair<IMethodSymbol, EditorMenuValidatorModel> entry in menus.Validators)
            {
                string path = entry.Value.Path;
                string prefix = $"[MenuItem(Validate = true)] on '{entry.Key.ToDisplayString()}'";
                if (!menus.Paths.Contains(path))
                    ReportEditorDeclaration(
                        scan,
                        entry.Key,
                        $"{prefix}: no [MenuItem(\"{path}\")] in this assembly to validate."
                    );
                else if (!validated.Add(path))
                    ReportEditorDeclaration(scan, entry.Key, $"{prefix}: menu path '{path}' already has a validator.");
                else
                    scan.MenuValidators.Add(entry.Value);
            }

            scan.MenuItems.Sort((left, right) => string.CompareOrdinal(left.Path, right.Path));
            scan.MenuValidators.Sort((left, right) => string.CompareOrdinal(left.Path, right.Path));
            scan.Shortcuts.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
        }

        private static object? NamedArgument(AttributeData attribute, string name)
        {
            foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
            {
                if (argument.Key == name)
                    return argument.Value.Value;
            }

            return null;
        }

        // The delegate expression that runs `method` (an Action) or, for a
        // predicate, asks it (a Func<bool>), or null after reporting why the
        // method cannot be declared. A method the generated class can name is
        // called directly; a private one is bound by name, which looks up one
        // method and runs nothing.
        private static string? StaticDelegateExpression(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            string label,
            bool predicate
        )
        {
            string name = method.ToDisplayString();
            bool returns = predicate ? method.ReturnType.SpecialType == SpecialType.System_Boolean : method.ReturnsVoid;
            string? error = null;
            if (!method.IsStatic || !returns || method.Parameters.Length != 0)
                error =
                    $"{label} method '{name}' must be static, return {(predicate ? "bool" : "void")} and take no "
                    + "parameters.";
            else if (method.IsGenericMethod || IsInGenericType(method.ContainingType))
                error = $"{label} method '{name}' must not be generic or declared in a generic type.";
            else if (!compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly))
                error =
                    $"{label} method '{name}' must be declared in a type visible to its assembly; it cannot be in a "
                    + "private or protected nested type.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return null;
            }

            string type = method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            if (compilation.IsSymbolAccessibleWithin(method, compilation.Assembly))
                return "static () => " + type + "." + method.Name + "()";

            return "global::Acacia.Editor.CompilerServices.EditorDeclarationTable."
                + (predicate ? "StaticPredicate" : "StaticAction")
                + "(typeof("
                + type
                + "), "
                + SymbolDisplay.FormatLiteral(method.Name, true)
                + ")";
        }

        // Each item as a command, then as an asset action under Assets/, a
        // create-menu entry under Create/ or a menu item elsewhere; then the
        // validators and the [Shortcut] commands.
        private static void AppendEditorMenus(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorMenuItemModel item in scan.MenuItems)
            {
                string[] segments = item.Path.Split('/');
                string commandId = MenuCommandLiteral(item.Path);
                string path = SymbolDisplay.FormatLiteral(item.Path, true);
                string displayName = SymbolDisplay.FormatLiteral(segments[segments.Length - 1], true);
                string order = item.Order.ToString(CultureInfo.InvariantCulture);
                sb.Append(TableCall(item))
                    .Append("Command(")
                    .Append(commandId)
                    .Append(", ")
                    .Append(displayName)
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(segments[0], true))
                    .Append(", \"\", ")
                    .Append(item.Run)
                    .AppendLine(");");
                switch (segments[0])
                {
                    case "Assets":
                        sb.Append(TableCall(item))
                            .Append("AssetAction(")
                            .Append(commandId)
                            .Append(", ")
                            .Append(path)
                            .Append(", ")
                            .Append(displayName)
                            .Append(", ")
                            .Append(order);
                        if (item.Extensions.Length > 0 || item.AssetHandler is not null)
                        {
                            sb.Append(", ");
                            if (item.Extensions.Length == 0)
                            {
                                sb.Append("null");
                            }
                            else
                            {
                                sb.Append("new string[] { ");
                                for (int index = 0; index < item.Extensions.Length; index++)
                                {
                                    if (index > 0)
                                        sb.Append(", ");
                                    sb.Append(SymbolDisplay.FormatLiteral(item.Extensions[index], true));
                                }
                                sb.Append(" }");
                            }

                            if (item.AssetHandler is not null)
                                sb.Append(", ").Append(item.AssetHandler);
                        }
                        sb.AppendLine(");");
                        break;
                    case "Create":
                        sb.Append(TableCall(item))
                            .Append("NodeCreation(")
                            .Append(commandId)
                            .Append(", ")
                            .Append(path)
                            .Append(", ")
                            .Append(displayName)
                            .Append(", ")
                            .Append(order)
                            .AppendLine(");");
                        break;
                    default:
                        sb.Append(TableCall(item))
                            .Append("MenuItem(")
                            .Append(path)
                            .Append(", ")
                            .Append(commandId)
                            .Append(", ")
                            .Append(order)
                            .AppendLine(");");
                        break;
                }

                if (item.Shortcut is not null)
                {
                    sb.Append(TableCall(item))
                        .Append("Shortcut(")
                        .Append(commandId)
                        .Append(", ")
                        .Append(SymbolDisplay.FormatLiteral(item.Shortcut, true))
                        .AppendLine(", null);");
                }
            }

            foreach (EditorMenuValidatorModel validator in scan.MenuValidators)
            {
                sb.Append(TableCall(validator))
                    .Append("MenuValidator(")
                    .Append(MenuCommandLiteral(validator.Path))
                    .Append(", ")
                    .Append(validator.Validate)
                    .AppendLine(");");
            }

            foreach (EditorShortcutModel shortcut in scan.Shortcuts)
            {
                string commandId = SymbolDisplay.FormatLiteral(shortcut.Id, true);
                sb.Append(TableCall(shortcut))
                    .Append("Command(")
                    .Append(commandId)
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(shortcut.MethodName, true))
                    .Append(", \"Shortcuts\", \"\", ")
                    .Append(shortcut.Run)
                    .AppendLine(");");
                sb.Append(TableCall(shortcut))
                    .Append("Shortcut(")
                    .Append(commandId)
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(shortcut.Chord, true))
                    .Append(", ")
                    .Append(shortcut.ContextCode is null ? "null" : "typeof(" + shortcut.ContextCode + ")")
                    .AppendLine(");");
            }
        }

        private static string MenuCommandLiteral(string path) => SymbolDisplay.FormatLiteral("menu:" + path, true);
    }
}
