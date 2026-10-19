// Lists the editor extensions an assembly declares with attributes and emits
// EditorDeclarations.g.cs: a table the editor reads through one assembly
// attribute, so loading an editor assembly never scans its types and never
// runs its code just to learn what it declares.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorNamespace = "Acacia.Editor";
        private const string EditorTableType = EditorNamespace + ".EditorDeclarationTable";

        private static readonly DiagnosticDescriptor InvalidEditorDeclarationRule = new DiagnosticDescriptor(
            id: "ACACIA701",
            title: "Invalid editor declaration",
            messageFormat: "{0}",
            category: "Acacia.Editor",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        // The hook attributes, in the order the hooks run within one reload or
        // play transition; the value is the EditorHook member each one names.
        private static readonly KeyValuePair<string, string>[] EditorHookAttributes =
        {
            new KeyValuePair<string, string>("OnCodeDeinitializingAttribute", "CodeDeinitializing"),
            new KeyValuePair<string, string>("OnCodeUnloadingAttribute", "CodeUnloading"),
            new KeyValuePair<string, string>("OnCodeLoadedAttribute", "CodeLoaded"),
            new KeyValuePair<string, string>("OnCodeInitializingAttribute", "CodeInitializing"),
            new KeyValuePair<string, string>("OnExitingEditModeAttribute", "ExitingEditMode"),
            new KeyValuePair<string, string>("OnExitingPlayModeAttribute", "ExitingPlayMode"),
            new KeyValuePair<string, string>("OnEnteringEditModeAttribute", "EnteringEditMode"),
        };

        private sealed class EditorDeclarationScan
        {
            public static readonly EditorDeclarationScan Empty = new EditorDeclarationScan();

            public readonly List<Diagnostic> Diagnostics = new List<Diagnostic>();
            public readonly List<EditorHookModel> Hooks = new List<EditorHookModel>();
            public readonly List<EditorMenuItemModel> MenuItems = new List<EditorMenuItemModel>();
            public readonly List<EditorWindowModel> Windows = new List<EditorWindowModel>();
            public readonly List<EditorGizmoModel> Gizmos = new List<EditorGizmoModel>();
            public readonly List<EditorOverlayModel> Overlays = new List<EditorOverlayModel>();
            public readonly List<EditorSettingsPageModel> SettingsPages = new List<EditorSettingsPageModel>();
            public readonly List<EditorToolModel> Tools = new List<EditorToolModel>();
            public readonly List<EditorImporterModel> Importers = new List<EditorImporterModel>();
            public readonly List<EditorComponentEditorModel> ComponentEditors = new List<EditorComponentEditorModel>();

            public bool IsEmpty =>
                Hooks.Count == 0
                && MenuItems.Count == 0
                && Windows.Count == 0
                && Gizmos.Count == 0
                && Overlays.Count == 0
                && SettingsPages.Count == 0
                && Tools.Count == 0
                && Importers.Count == 0
                && ComponentEditors.Count == 0;
        }

        private sealed class EditorHookModel
        {
            public EditorHookModel(int hookIndex, int order, string typeName, string methodName, string run)
            {
                HookIndex = hookIndex;
                Order = order;
                TypeName = typeName;
                MethodName = methodName;
                Run = run;
            }

            public int HookIndex { get; }
            public int Order { get; }
            public string TypeName { get; }
            public string MethodName { get; }
            public string Run { get; }
        }

        private sealed class EditorMenuItemModel
        {
            public EditorMenuItemModel(string path, int order, string run)
            {
                Path = path;
                Order = order;
                Run = run;
            }

            public string Path { get; }
            public int Order { get; }
            public string Run { get; }
        }

        // An EditorWindow subclass, whether the generated code can construct
        // it, and the fields a reload keeps as (declaring type, field name).
        private sealed class EditorWindowModel
        {
            public EditorWindowModel(string typeName, string codeName, bool creatable, List<KeyValuePair<string, string>> fields)
            {
                TypeName = typeName;
                CodeName = codeName;
                Creatable = creatable;
                Fields = fields;
            }

            public string TypeName { get; }
            public string CodeName { get; }
            public bool Creatable { get; }
            public List<KeyValuePair<string, string>> Fields { get; }
        }

        private static void RegisterEditorDeclarations(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValueProvider<EditorDeclarationScan> scan =
                context.CompilationProvider.Select(static (compilation, _) => ScanEditorDeclarations(compilation));
            context.RegisterSourceOutput(scan, static (spc, result) =>
            {
                foreach (Diagnostic diagnostic in result.Diagnostics)
                {
                    spc.ReportDiagnostic(diagnostic);
                }

                if (!result.IsEmpty)
                {
                    spc.AddSource(
                        "EditorDeclarations.g.cs",
                        SourceText.From(BuildEditorDeclarations(result), Encoding.UTF8));
                }
            });
        }

        private static EditorDeclarationScan ScanEditorDeclarations(Compilation compilation)
        {
            if (compilation.GetTypeByMetadataName(EditorTableType) is null)
            {
                return EditorDeclarationScan.Empty;
            }

            INamedTypeSymbol? windowBase = compilation.GetTypeByMetadataName(EditorNamespace + ".Windows.EditorWindow");
            INamedTypeSymbol? overlayBase = compilation.GetTypeByMetadataName(EditorViewportsNamespace + ".EditorOverlay");
            INamedTypeSymbol? settingsPageBase = compilation.GetTypeByMetadataName(EditorSettingsNamespace + ".SettingsPage");
            INamedTypeSymbol? toolBase = compilation.GetTypeByMetadataName(EditorAuthoringNamespace + ".EditorTool");
            INamedTypeSymbol? componentEditorBase = compilation.GetTypeByMetadataName(ComponentEditorBase);
            var scan = new EditorDeclarationScan();
            var menuPaths = new HashSet<string>(StringComparer.Ordinal);
            var overlayIds = new HashSet<string>(StringComparer.Ordinal);
            var settingsPaths = new HashSet<string>(StringComparer.Ordinal);
            var toolIds = new HashSet<string>(StringComparer.Ordinal);
            var importerIds = new HashSet<string>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol type in SourceTypes(compilation.Assembly.GlobalNamespace))
            {
                if (windowBase is not null && InheritsFrom(type, windowBase))
                {
                    AddEditorWindow(compilation, scan, type, windowBase);
                }

                AddEditorOverlay(compilation, scan, overlayIds, overlayBase, type);
                AddEditorSettingsPage(compilation, scan, settingsPaths, settingsPageBase, type);
                if (toolBase is not null)
                {
                    AddEditorTool(compilation, scan, toolIds, type, toolBase);
                }

                AddEditorImporter(compilation, scan, importerIds, type);

                if (componentEditorBase is not null)
                {
                    AddComponentEditor(compilation, scan, type, componentEditorBase);
                }

                foreach (ISymbol member in type.GetMembers())
                {
                    if (member is IMethodSymbol { MethodKind: MethodKind.Ordinary } method)
                    {
                        AddEditorMethod(compilation, scan, menuPaths, method);
                    }
                }
            }

            // The run order within one hook: [ExecutionOrder], then type full
            // name, then method name, both ordinal.
            scan.Hooks.Sort((left, right) =>
            {
                int byHook = left.HookIndex.CompareTo(right.HookIndex);
                if (byHook != 0)
                    return byHook;
                int byOrder = left.Order.CompareTo(right.Order);
                if (byOrder != 0)
                    return byOrder;
                int byType = string.CompareOrdinal(left.TypeName, right.TypeName);
                return byType != 0 ? byType : string.CompareOrdinal(left.MethodName, right.MethodName);
            });
            scan.MenuItems.Sort((left, right) => string.CompareOrdinal(left.Path, right.Path));
            scan.Windows.Sort((left, right) => string.CompareOrdinal(left.TypeName, right.TypeName));
            SortEditorGizmos(scan.Gizmos);
            scan.Overlays.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
            scan.SettingsPages.Sort((left, right) => string.CompareOrdinal(left.Path, right.Path));
            scan.Tools.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
            scan.Importers.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
            SortComponentEditors(scan);
            return scan;
        }

        private static IEnumerable<INamedTypeSymbol> SourceTypes(INamespaceSymbol root)
        {
            var pending = new Stack<INamespaceOrTypeSymbol>();
            pending.Push(root);
            while (pending.Count > 0)
            {
                INamespaceOrTypeSymbol current = pending.Pop();
                if (current is INamespaceSymbol ns)
                {
                    foreach (INamespaceSymbol child in ns.GetNamespaceMembers())
                        pending.Push(child);
                }
                else if (current is INamedTypeSymbol type)
                {
                    yield return type;
                }

                foreach (INamedTypeSymbol nested in current.GetTypeMembers())
                    pending.Push(nested);
            }
        }

        private static bool InheritsFrom(INamedTypeSymbol type, INamedTypeSymbol baseType)
        {
            for (INamedTypeSymbol? current = type.BaseType; current is not null; current = current.BaseType)
            {
                if (SymbolEqualityComparer.Default.Equals(current, baseType))
                    return true;
            }

            return false;
        }

        // A window the generated code can name is listed with the fields a
        // reload keeps, by the rule script fields follow. A generic window, or
        // one nested out of the assembly's reach, is not listed and reopens
        // fresh after a reload.
        private static void AddEditorWindow(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol type,
            INamedTypeSymbol windowBase)
        {
            if (type.IsAbstract || IsInGenericType(type) ||
                !compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                return;

            var fields = new List<KeyValuePair<string, string>>();
            for (INamedTypeSymbol? current = type;
                 current is not null && !SymbolEqualityComparer.Default.Equals(current, windowBase);
                 current = current.BaseType)
            {
                string declaring = current.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                foreach (IFieldSymbol field in current.GetMembers().OfType<IFieldSymbol>())
                {
                    if (!field.IsImplicitlyDeclared && IsSerializableAggregateField(field))
                        fields.Add(new KeyValuePair<string, string>(declaring, field.Name));
                }
            }

            bool creatable = type.InstanceConstructors.Any(ctor =>
                ctor.Parameters.Length == 0 && compilation.IsSymbolAccessibleWithin(ctor, compilation.Assembly));
            scan.Windows.Add(new EditorWindowModel(
                MetadataFullName(type),
                type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                creatable,
                fields));
        }

        // [ExecutionOrder] on the hook method, else on its class; 0 without one.
        private static int HookOrder(IMethodSymbol method)
        {
            foreach (ISymbol symbol in new ISymbol[] { method, method.ContainingType })
            {
                foreach (AttributeData attribute in symbol.GetAttributes())
                {
                    if (IsExactEngineType(attribute.AttributeClass, "ExecutionOrderAttribute") &&
                        attribute.ConstructorArguments.Length == 1 &&
                        attribute.ConstructorArguments[0].Value is int order)
                        return order;
                }
            }

            return 0;
        }

        private static void AddEditorMethod(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> menuPaths,
            IMethodSymbol method)
        {
            foreach (AttributeData attribute in method.GetAttributes())
            {
                INamedTypeSymbol? attributeClass = attribute.AttributeClass;
                if (attributeClass is not null && IsDrawGizmoAttribute(attributeClass))
                {
                    AddEditorGizmo(compilation, scan, method, attribute);
                    continue;
                }

                if (attributeClass is null || attributeClass.ContainingNamespace?.ToDisplayString() != EditorNamespace)
                    continue;

                int hookIndex = Array.FindIndex(EditorHookAttributes, entry => entry.Key == attributeClass.Name);
                bool isMenuItem = attributeClass.Name == "MenuItemAttribute";
                if (hookIndex < 0 && !isMenuItem)
                    continue;

                string label = "[" + attributeClass.Name.Substring(0, attributeClass.Name.Length - "Attribute".Length) + "]";
                string? run = StaticActionExpression(compilation, scan, method, label);
                if (run is null)
                    continue;

                if (hookIndex >= 0)
                {
                    scan.Hooks.Add(new EditorHookModel(
                        hookIndex,
                        HookOrder(method),
                        MetadataFullName(method.ContainingType),
                        method.Name,
                        run));
                    continue;
                }

                string? path = attribute.ConstructorArguments.Length == 1
                    ? attribute.ConstructorArguments[0].Value as string
                    : null;
                string? pathError = EditorMenuPathError(path);
                if (pathError is not null)
                {
                    ReportEditorDeclaration(scan, method, $"{label} on '{method.ToDisplayString()}': {pathError}");
                    continue;
                }

                if (!menuPaths.Add(path!))
                {
                    ReportEditorDeclaration(
                        scan,
                        method,
                        $"{label} on '{method.ToDisplayString()}': menu path '{path}' is already declared in this assembly.");
                    continue;
                }

                int order = 0;
                foreach (KeyValuePair<string, TypedConstant> argument in attribute.NamedArguments)
                {
                    if (argument.Key == "Order" && argument.Value.Value is int value)
                        order = value;
                }

                scan.MenuItems.Add(new EditorMenuItemModel(path!, order, run));
            }
        }

        // The delegate expression that runs `method`, or null after reporting
        // why the method cannot be declared. A method the generated class can
        // name is called directly; a private one is bound by name, which looks
        // up one method and runs nothing.
        private static string? StaticActionExpression(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            string label)
        {
            string name = method.ToDisplayString();
            string? error = null;
            if (!method.IsStatic || !method.ReturnsVoid || method.Parameters.Length != 0)
                error = $"{label} method '{name}' must be static, return void and take no parameters.";
            else if (method.IsGenericMethod || IsInGenericType(method.ContainingType))
                error = $"{label} method '{name}' must not be generic or declared in a generic type.";
            else if (!compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly))
                error = $"{label} method '{name}' must be declared in a type visible to its assembly; it cannot be in a private or protected nested type.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return null;
            }

            string type = method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            if (compilation.IsSymbolAccessibleWithin(method, compilation.Assembly))
                return "static () => " + type + "." + method.Name + "()";

            return "global::Acacia.Editor.EditorDeclarationTable.StaticAction(typeof(" + type + "), " +
                SymbolDisplay.FormatLiteral(method.Name, true) + ")";
        }

        private static string? EditorMenuPathError(string? path)
        {
            if (path is null || string.IsNullOrWhiteSpace(path))
                return "the menu path must not be empty.";
            if (path.Trim() != path)
                return $"menu path '{path}' must not have leading or trailing whitespace.";
            string[] segments = path.Split('/');
            if (segments.Any(segment => string.IsNullOrWhiteSpace(segment)))
                return $"menu path '{path}' must not contain empty segments.";
            if (segments.Length < 2)
                return $"menu path '{path}' must name a menu and an item, as in 'Tools/Bake'.";
            return null;
        }

        private static bool IsInGenericType(INamedTypeSymbol? type)
        {
            for (INamedTypeSymbol? current = type; current is not null; current = current.ContainingType)
            {
                if (current.IsGenericType)
                    return true;
            }

            return false;
        }

        // The name reflection reports as Type.FullName: namespace segments
        // joined by '.', nested types by '+'.
        private static string MetadataFullName(INamedTypeSymbol type)
        {
            string name = type.MetadataName;
            for (INamedTypeSymbol? outer = type.ContainingType; outer is not null; outer = outer.ContainingType)
                name = outer.MetadataName + "+" + name;
            string ns = type.ContainingNamespace is { IsGlobalNamespace: false } containing
                ? containing.ToDisplayString() + "."
                : string.Empty;
            return ns + name;
        }

        private static void ReportEditorDeclaration(EditorDeclarationScan scan, ISymbol symbol, string message)
        {
            Location location = symbol.Locations.FirstOrDefault() ?? Location.None;
            scan.Diagnostics.Add(Diagnostic.Create(InvalidEditorDeclarationRule, location, message));
        }

        private static string BuildEditorDeclarations(EditorDeclarationScan scan)
        {
            var sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("// The editor extensions this assembly declares with attributes, listed at");
            sb.AppendLine("// compile time so the editor reads them without scanning the assembly.");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine("[assembly: global::Acacia.Editor.EditorDeclarationTableAttribute(typeof(global::Acacia.Generated.EditorDeclarations))]");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine("    internal sealed class EditorDeclarations : global::Acacia.Editor.EditorDeclarationSource");
            sb.AppendLine("    {");
            sb.AppendLine("        public override void Declare(global::Acacia.Editor.EditorDeclarationTable table)");
            sb.AppendLine("        {");
            foreach (EditorHookModel hook in scan.Hooks)
            {
                sb.Append("            table.Hook(global::Acacia.Editor.EditorHook.")
                    .Append(EditorHookAttributes[hook.HookIndex].Value).Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(hook.TypeName, true)).Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(hook.MethodName, true)).Append(", ")
                    .Append(hook.Order.ToString(System.Globalization.CultureInfo.InvariantCulture)).Append(", ")
                    .Append(hook.Run).AppendLine(");");
            }

            foreach (EditorMenuItemModel item in scan.MenuItems)
            {
                string[] segments = item.Path.Split('/');
                string commandId = SymbolDisplay.FormatLiteral("menu:" + item.Path, true);
                sb.Append("            table.Command(")
                    .Append(commandId).Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(segments[segments.Length - 1], true)).Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(segments[0], true)).Append(", \"\", ")
                    .Append(item.Run).AppendLine(");");
                sb.Append("            table.MenuItem(")
                    .Append(SymbolDisplay.FormatLiteral(item.Path, true)).Append(", ")
                    .Append(commandId).Append(", ")
                    .Append(item.Order.ToString(System.Globalization.CultureInfo.InvariantCulture))
                    .AppendLine(");");
            }

            foreach (EditorWindowModel window in scan.Windows)
            {
                sb.Append("            table.Window(typeof(").Append(window.CodeName).Append("), ")
                    .Append(window.Creatable ? "static () => new " + window.CodeName + "()" : "null")
                    .AppendLine(", new global::Acacia.Editor.EditorWindowField[]")
                    .AppendLine("            {");
                foreach (KeyValuePair<string, string> field in window.Fields)
                {
                    sb.Append("                new global::Acacia.Editor.EditorWindowField(typeof(")
                        .Append(field.Key).Append("), ")
                        .Append(SymbolDisplay.FormatLiteral(field.Value, true)).AppendLine("),");
                }

                sb.AppendLine("            });");
            }

            AppendEditorGizmos(sb, scan);
            AppendEditorOverlays(sb, scan);
            AppendEditorSettingsPages(sb, scan);
            AppendEditorTools(sb, scan);
            AppendEditorImporters(sb, scan);
            foreach (EditorComponentEditorModel editor in scan.ComponentEditors)
            {
                sb.Append("            table.ComponentEditor(")
                    .Append(SymbolDisplay.FormatLiteral(editor.ComponentType, true)).Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(editor.TypeName, true)).Append(", static () => new ")
                    .Append(editor.CodeName).AppendLine("());");
            }

            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }
    }
}
