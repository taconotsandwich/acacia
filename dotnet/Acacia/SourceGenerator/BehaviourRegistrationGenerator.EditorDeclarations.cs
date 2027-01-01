// Lists the editor extensions an assembly declares with attributes and emits
// EditorDeclarations.g.cs: a table the editor reads through one assembly
// attribute, so loading an editor assembly never scans its types and never
// runs its code just to learn what it declares. A declaration from a source
// an engine package owns is listed only when the open project enables that
// package.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorNamespace = "Acacia.Editor";
        private const string EditorTableType = EditorNamespace + ".CompilerServices.EditorDeclarationTable";

        // The Compile item metadata the managed-sources catalog gives a source
        // an engine package owns: clauses joined by ',' that each need one of
        // their '|'-joined packages.
        private const string EnginePackagesMetadata = "build_metadata.Compile.AcaciaEnginePackages";

        private static readonly DiagnosticDescriptor InvalidEditorDeclarationRule = new DiagnosticDescriptor(
            id: "ACACIA701",
            title: "Invalid editor declaration",
            messageFormat: "{0}",
            category: "Acacia.Editor",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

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
            public static readonly EditorDeclarationScan Empty = new EditorDeclarationScan(null);

            private readonly AnalyzerConfigOptionsProvider? _options;

            public EditorDeclarationScan(AnalyzerConfigOptionsProvider? options)
            {
                _options = options;
            }

            public readonly List<Diagnostic> Diagnostics = new List<Diagnostic>();
            public readonly List<RouteModel> Routes = new List<RouteModel>();
            public readonly List<EditorHookModel> Hooks = new List<EditorHookModel>();
            public readonly List<EditorMenuItemModel> MenuItems = new List<EditorMenuItemModel>();
            public readonly List<EditorMenuValidatorModel> MenuValidators = new List<EditorMenuValidatorModel>();
            public readonly List<EditorShortcutModel> Shortcuts = new List<EditorShortcutModel>();
            public readonly List<EditorWindowModel> Windows = new List<EditorWindowModel>();
            public readonly List<string> WindowUpdates = new List<string>();
            public readonly List<EditorGizmoModel> Gizmos = new List<EditorGizmoModel>();
            public readonly List<EditorOverlayModel> Overlays = new List<EditorOverlayModel>();
            public readonly List<EditorSettingsPageModel> SettingsPages = new List<EditorSettingsPageModel>();
            public readonly List<EditorToolModel> Tools = new List<EditorToolModel>();
            public readonly List<EditorImporterModel> Importers = new List<EditorImporterModel>();
            public readonly List<EditorComponentEditorModel> ComponentEditors = new List<EditorComponentEditorModel>();
            public readonly List<EditorFieldDrawerModel> FieldDrawers = new List<EditorFieldDrawerModel>();
            public readonly List<EditorProcessorModel> BuildProcessors = new List<EditorProcessorModel>();
            public readonly List<EditorProcessorModel> AssetPostprocessors = new List<EditorProcessorModel>();
            public readonly List<EditorGraphExtensionModel> GraphSchemas = new List<EditorGraphExtensionModel>();
            public readonly List<EditorGraphExtensionModel> GraphLiveAdapters = new List<EditorGraphExtensionModel>();
            public readonly List<EditorGraphExtensionModel> GraphNodePreviewProviders =
                new List<EditorGraphExtensionModel>();

            // A validator is listed only beside its item, so it never makes a
            // table on its own.
            public bool IsEmpty =>
                Hooks.Count == 0
                && Routes.Count == 0
                && MenuItems.Count == 0
                && Shortcuts.Count == 0
                && Windows.Count == 0
                && WindowUpdates.Count == 0
                && Gizmos.Count == 0
                && Overlays.Count == 0
                && SettingsPages.Count == 0
                && Tools.Count == 0
                && Importers.Count == 0
                && ComponentEditors.Count == 0
                && FieldDrawers.Count == 0
                && BuildProcessors.Count == 0
                && AssetPostprocessors.Count == 0
                && GraphSchemas.Count == 0
                && GraphLiveAdapters.Count == 0
                && GraphNodePreviewProviders.Count == 0;

            // `model`, owned by the engine packages of every source that
            // declares `symbol`.
            public T Owned<T>(T model, ISymbol symbol)
                where T : EditorDeclarationModel
            {
                if (_options is not null)
                {
                    model.Requires = string.Join(
                        ",",
                        symbol
                            .DeclaringSyntaxReferences.Select(reference =>
                                _options
                                    .GetOptions(reference.SyntaxTree)
                                    .TryGetValue(EnginePackagesMetadata, out string? value)
                                    ? value.Trim()
                                    : string.Empty
                            )
                            .Where(value => value.Length != 0)
                            .Distinct(StringComparer.Ordinal)
                            .OrderBy(value => value, StringComparer.Ordinal)
                    );
                }

                return model;
            }
        }

        // One declaration of the table. Requires names the engine packages
        // that own it, as EnginePackagesMetadata spells them; empty for the
        // editor core and for any assembly the catalog does not cover.
        private abstract class EditorDeclarationModel
        {
            public string Requires { get; set; } = string.Empty;
        }

        private sealed class EditorHookModel : EditorDeclarationModel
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

        // An EditorWindow subclass and whether the generated code can construct
        // it. The tree codec generator emits the codec for the fields a reload keeps.
        private sealed class EditorWindowModel : EditorDeclarationModel
        {
            public EditorWindowModel(string typeName, string codeName, bool creatable, string? descriptor)
            {
                TypeName = typeName;
                CodeName = codeName;
                Creatable = creatable;
                Descriptor = descriptor;
            }

            public string TypeName { get; }
            public string CodeName { get; }
            public bool Creatable { get; }
            public string? Descriptor { get; }
        }

        private static void RegisterEditorDeclarations(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValueProvider<EditorDeclarationScan> scan = context
                .CompilationProvider.Combine(context.AnalyzerConfigOptionsProvider)
                .Select(static (inputs, _) => ScanEditorDeclarations(inputs.Left, inputs.Right));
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
                        SourceText.From(BuildEditorDeclarations(result), Encoding.UTF8)
                    );
                }
            });
        }

        private static EditorDeclarationScan ScanEditorDeclarations(
            Compilation compilation,
            AnalyzerConfigOptionsProvider options
        )
        {
            compilation = compilation.WithOptions(
                compilation.Options.WithMetadataImportOptions(MetadataImportOptions.All)
            );
            if (compilation.GetTypeByMetadataName(EditorTableType) is null)
            {
                return EditorDeclarationScan.Empty;
            }

            INamedTypeSymbol? windowBase = compilation.GetTypeByMetadataName(EditorNamespace + ".Windows.EditorWindow");
            INamedTypeSymbol? overlayBase = compilation.GetTypeByMetadataName(
                EditorViewportsNamespace + ".EditorOverlay"
            );
            INamedTypeSymbol? settingsPageBase = compilation.GetTypeByMetadataName(
                EditorSettingsNamespace + ".SettingsPage"
            );
            INamedTypeSymbol? toolBase = compilation.GetTypeByMetadataName(EditorAuthoringNamespace + ".EditorTool");
            INamedTypeSymbol? componentEditorUntypedBase = compilation.GetTypeByMetadataName(
                ComponentEditorUntypedBase
            );
            INamedTypeSymbol? componentEditorBase = compilation.GetTypeByMetadataName(ComponentEditorBase);
            INamedTypeSymbol? componentEditorAttribute = compilation.GetTypeByMetadataName(
                CustomComponentEditorAttributeName
            );
            INamedTypeSymbol? fieldDrawerBase = compilation.GetTypeByMetadataName(FieldDrawerBase);
            INamedTypeSymbol? fieldDrawerAttribute = compilation.GetTypeByMetadataName(CustomFieldDrawerAttributeName);
            INamedTypeSymbol? buildProcessorBase = compilation.GetTypeByMetadataName(BuildProcessorType);
            INamedTypeSymbol? assetPostprocessorBase = compilation.GetTypeByMetadataName(AssetPostprocessorType);
            INamedTypeSymbol? graphSchemaBase = compilation.GetTypeByMetadataName(
                EditorGraphsNamespace + ".GraphSchemaProvider"
            );
            INamedTypeSymbol? graphLiveAdapterBase = compilation.GetTypeByMetadataName(
                EditorGraphsNamespace + ".GraphLiveAdapter"
            );
            INamedTypeSymbol? graphNodePreviewProviderBase = compilation.GetTypeByMetadataName(
                EditorGraphsNamespace + ".GraphNodePreviewProvider"
            );
            var scan = new EditorDeclarationScan(options);
            var menus = new EditorMenuScan();
            var windowIds = new HashSet<string>(StringComparer.Ordinal);
            var overlayIds = new HashSet<string>(StringComparer.Ordinal);
            var settingsPaths = new HashSet<string>(StringComparer.Ordinal);
            var toolIds = new HashSet<string>(StringComparer.Ordinal);
            var importerIds = new HashSet<string>(StringComparer.Ordinal);
            var graphSchemaDomains = new HashSet<string>(StringComparer.Ordinal);
            var graphLiveDomains = new HashSet<string>(StringComparer.Ordinal);
            var graphPreviewDomains = new HashSet<string>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol type in SourceTypes(compilation.Assembly.GlobalNamespace))
            {
                AddEditorWindow(compilation, scan, windowIds, type, windowBase);

                AddEditorOverlay(compilation, scan, overlayIds, overlayBase, type);
                AddEditorSettingsPage(compilation, scan, settingsPaths, settingsPageBase, type);
                AddEditorGraphSchema(compilation, scan, graphSchemaDomains, graphSchemaBase, type);
                AddEditorGraphLiveAdapter(compilation, scan, graphLiveDomains, graphLiveAdapterBase, type);
                AddEditorGraphNodePreviewProvider(
                    compilation,
                    scan,
                    graphPreviewDomains,
                    graphNodePreviewProviderBase,
                    type
                );
                if (toolBase is not null)
                {
                    AddEditorTool(compilation, scan, toolIds, type, toolBase);
                }

                AddEditorImporter(compilation, scan, importerIds, type);

                if (componentEditorUntypedBase is not null || componentEditorBase is not null)
                {
                    AddComponentEditor(
                        compilation,
                        scan,
                        type,
                        componentEditorUntypedBase,
                        componentEditorBase,
                        componentEditorAttribute
                    );
                }

                if (fieldDrawerBase is not null)
                {
                    AddFieldDrawer(compilation, scan, type, fieldDrawerBase, fieldDrawerAttribute);
                }

                if (buildProcessorBase is not null && InheritsFrom(type, buildProcessorBase))
                {
                    AddEditorProcessor(compilation, scan, scan.BuildProcessors, type, "BuildProcessor");
                }

                if (assetPostprocessorBase is not null && InheritsFrom(type, assetPostprocessorBase))
                {
                    AddEditorProcessor(compilation, scan, scan.AssetPostprocessors, type, "AssetPostprocessor");
                }

                foreach (ISymbol member in type.GetMembers())
                {
                    if (member is IMethodSymbol { MethodKind: MethodKind.Ordinary } method)
                    {
                        AddEditorMethod(compilation, scan, menus, method, windowBase);
                    }
                }
            }

            // The run order within one hook: [ExecutionOrder], then type full
            // name, then method name, both ordinal.
            scan.Hooks.Sort(
                (left, right) =>
                {
                    int byHook = left.HookIndex.CompareTo(right.HookIndex);
                    if (byHook != 0)
                        return byHook;
                    int byOrder = left.Order.CompareTo(right.Order);
                    if (byOrder != 0)
                        return byOrder;
                    int byType = string.CompareOrdinal(left.TypeName, right.TypeName);
                    return byType != 0 ? byType : string.CompareOrdinal(left.MethodName, right.MethodName);
                }
            );
            ResolveEditorMenuValidators(scan, menus);
            scan.Windows.Sort((left, right) => string.CompareOrdinal(left.TypeName, right.TypeName));
            scan.WindowUpdates.Sort(StringComparer.Ordinal);
            SortEditorGizmos(scan.Gizmos);
            scan.Overlays.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
            scan.SettingsPages.Sort((left, right) => string.CompareOrdinal(left.Path, right.Path));
            scan.Tools.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
            scan.Importers.Sort((left, right) => string.CompareOrdinal(left.Id, right.Id));
            SortComponentEditors(scan);
            SortFieldDrawers(scan);
            SortEditorProcessors(scan.BuildProcessors);
            SortEditorProcessors(scan.AssetPostprocessors);
            scan.GraphSchemas.Sort((left, right) => string.CompareOrdinal(left.Domain, right.Domain));
            scan.GraphLiveAdapters.Sort((left, right) => string.CompareOrdinal(left.Domain, right.Domain));
            scan.GraphNodePreviewProviders.Sort((left, right) => string.CompareOrdinal(left.Domain, right.Domain));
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

        // Unsupported persistent shapes are errors, including runtime-only
        // windows; never silently omit their fields from the generated table.
        private static void AddEditorWindow(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> ids,
            INamedTypeSymbol type,
            INamedTypeSymbol? windowBase
        )
        {
            string? descriptor = DeclaredWindowDescriptor(compilation, scan, ids, type, windowBase);
            if (windowBase is null || !InheritsFrom(type, windowBase))
                return;
            if (type.IsAbstract)
                return;
            if (OverridesWindowUpdate(type, windowBase))
                scan.WindowUpdates.Add(MetadataFullName(type));
            if (WindowStateDiagnostic(compilation, type, windowBase) is { } invalid)
            {
                scan.Diagnostics.Add(invalid);
                return;
            }
            if (IsInGenericType(type) || !compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                return;

            bool creatable = GeneratorTypes.HasCallableParameterlessConstructor(type, compilation);
            scan.Windows.Add(
                scan.Owned(
                    new EditorWindowModel(
                        MetadataFullName(type),
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        creatable,
                        descriptor
                    ),
                    type
                )
            );
        }

        // [ExecutionOrder] on the hook method, else on its class; 0 without one.
        private static int HookOrder(IMethodSymbol method) =>
            ExecutionOrder(method) ?? ExecutionOrder(method.ContainingType) ?? 0;

        private static void AddEditorMethod(
            Compilation compilation,
            EditorDeclarationScan scan,
            EditorMenuScan menus,
            IMethodSymbol method,
            INamedTypeSymbol? windowBase
        )
        {
            foreach (AttributeData attribute in method.GetAttributes())
            {
                INamedTypeSymbol? attributeClass = attribute.AttributeClass;
                if (attributeClass?.ToDisplayString() == "Acacia.Editor.Routes.RouteAttribute")
                {
                    AddRoute(compilation, scan, method, attribute);
                    continue;
                }
                if (attributeClass is not null && IsDrawGizmoAttribute(attributeClass))
                {
                    AddEditorGizmo(compilation, scan, method, attribute);
                    continue;
                }

                string? attributeNamespace = attributeClass?.ContainingNamespace?.ToDisplayString();
                if (attributeNamespace == EditorWindowsNamespace && attributeClass!.Name == "MenuItemAttribute")
                {
                    AddEditorMenuItem(compilation, scan, menus, method, attribute);
                    continue;
                }

                if (attributeNamespace == EditorWindowsNamespace && attributeClass!.Name == "ShortcutAttribute")
                {
                    AddEditorShortcut(compilation, scan, menus, method, attribute, windowBase);
                    continue;
                }

                if (attributeNamespace != EditorNamespace)
                    continue;

                int hookIndex = Array.FindIndex(EditorHookAttributes, entry => entry.Key == attributeClass!.Name);
                if (hookIndex < 0)
                    continue;

                string label =
                    "[" + attributeClass!.Name.Substring(0, attributeClass.Name.Length - "Attribute".Length) + "]";
                string? run = EditorHookDelegateExpression(
                    compilation,
                    scan,
                    method,
                    label,
                    EditorHookAttributes[hookIndex].Value
                );
                if (run is not null)
                {
                    scan.Hooks.Add(
                        scan.Owned(
                            new EditorHookModel(
                                hookIndex,
                                HookOrder(method),
                                MetadataFullName(method.ContainingType),
                                method.Name,
                                run
                            ),
                            method
                        )
                    );
                }
            }
        }

        private static string? EditorHookDelegateExpression(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            string label,
            string hookName
        )
        {
            string? reasonTypeName = hookName switch
            {
                "CodeLoaded" or "CodeInitializing" => EditorNamespace + ".CodeLoadReason",
                "CodeDeinitializing" or "CodeUnloading" => EditorNamespace + ".CodeUnloadReason",
                _ => null,
            };
            if (reasonTypeName is null)
                return StaticDelegateExpression(compilation, scan, method, label, predicate: false);

            string name = method.ToDisplayString();
            INamedTypeSymbol? reasonType = compilation.GetTypeByMetadataName(reasonTypeName);
            string reasonShortName = hookName is "CodeLoaded" or "CodeInitializing"
                ? "CodeLoadReason"
                : "CodeUnloadReason";
            bool takesReason = false;
            string? error = null;
            if (!method.IsStatic || !method.ReturnsVoid)
            {
                error =
                    $"{label} method '{name}' must be static, return void, and take no parameters or one "
                    + $"{reasonShortName} parameter.";
            }
            else if (method.Parameters.Length == 1)
            {
                IParameterSymbol parameter = method.Parameters[0];
                if (
                    parameter.RefKind != RefKind.None
                    || reasonType is null
                    || !SymbolEqualityComparer.Default.Equals(parameter.Type, reasonType)
                )
                {
                    error =
                        $"{label} method '{name}' must be static, return void, and take no parameters or one "
                        + $"{reasonShortName} parameter.";
                }
                else
                {
                    takesReason = true;
                }
            }
            else if (method.Parameters.Length != 0)
            {
                error =
                    $"{label} method '{name}' must be static, return void, and take no parameters or one "
                    + $"{reasonShortName} parameter.";
            }
            else if (method.IsGenericMethod || IsInGenericType(method.ContainingType))
            {
                error = $"{label} method '{name}' must not be generic or declared in a generic type.";
            }
            else if (!compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly))
            {
                error =
                    $"{label} method '{name}' must be declared in a type visible to its assembly; it cannot be in a "
                    + "private or protected nested type.";
            }

            if (error is null && takesReason)
            {
                if (method.IsGenericMethod || IsInGenericType(method.ContainingType))
                    error = $"{label} method '{name}' must not be generic or declared in a generic type.";
                else if (!compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly))
                    error =
                        $"{label} method '{name}' must be declared in a type visible to its assembly; it cannot be in "
                        + "a private or protected nested type.";
            }

            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return null;
            }

            string type = method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            if (!takesReason)
            {
                if (compilation.IsSymbolAccessibleWithin(method, compilation.Assembly))
                    return "static () => " + type + "." + method.Name + "()";
                return "global::Acacia.Editor.CompilerServices.EditorDeclarationTable.StaticAction(typeof("
                    + type
                    + "), "
                    + SymbolDisplay.FormatLiteral(method.Name, true)
                    + ")";
            }

            string reasonCodeType = "global::" + reasonTypeName;
            if (compilation.IsSymbolAccessibleWithin(method, compilation.Assembly))
                return "static (" + reasonCodeType + " reason) => " + type + "." + method.Name + "(reason)";

            string helper = hookName is "CodeLoaded" or "CodeInitializing" ? "StaticLoadHook" : "StaticUnloadHook";
            return "global::Acacia.Editor.CompilerServices.EditorDeclarationTable."
                + helper
                + "(typeof("
                + type
                + "), "
                + SymbolDisplay.FormatLiteral(method.Name, true)
                + ")";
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

        // The start of the statement that lists `model` in the table: guarded
        // by the packages that own it, if any.
        private static string TableCall(EditorDeclarationModel model) =>
            model.Requires.Length == 0
                ? "            table."
                : "            if (table.Admits(" + SymbolDisplay.FormatLiteral(model.Requires, true) + ")) table.";

        private static string BuildEditorDeclarations(EditorDeclarationScan scan)
        {
            var sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("// The editor extensions this assembly declares with attributes, listed at");
            sb.AppendLine("// compile time so the editor reads them without scanning the assembly.");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            sb.AppendLine(
                "[assembly: global::Acacia.Editor.CompilerServices.EditorDeclarationTableAttribute("
                    + "typeof(global::Acacia.Generated.EditorDeclarations))]"
            );
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Generated");
            sb.AppendLine("{");
            sb.AppendLine(
                "    file sealed class EditorDeclarations : "
                    + "global::Acacia.Editor.CompilerServices.EditorDeclarationSource"
            );
            sb.AppendLine("    {");
            sb.AppendLine(
                "        public override void Declare("
                    + "global::Acacia.Editor.CompilerServices.EditorDeclarationTable table)"
            );
            sb.AppendLine("        {");
            foreach (EditorHookModel hook in scan.Hooks)
            {
                sb.Append(TableCall(hook))
                    .Append("Hook(global::Acacia.Editor.CompilerServices.EditorHook.")
                    .Append(EditorHookAttributes[hook.HookIndex].Value)
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(hook.TypeName, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(hook.MethodName, true))
                    .Append(", ")
                    .Append(hook.Order.ToString(System.Globalization.CultureInfo.InvariantCulture))
                    .Append(", ")
                    .Append(hook.Run)
                    .AppendLine(");");
            }

            AppendEditorMenus(sb, scan);
            foreach (string typeName in scan.WindowUpdates)
                sb.Append("            table.WindowUpdates(")
                    .Append(SymbolDisplay.FormatLiteral(typeName, true))
                    .AppendLine(");");
            foreach (EditorWindowModel window in scan.Windows)
            {
                sb.Append(TableCall(window))
                    .Append("Window<")
                    .Append(window.CodeName)
                    .Append(">(")
                    .Append(window.Creatable ? "static () => new " + window.CodeName + "()" : "null");
                if (window.Descriptor is not null)
                    sb.Append(", ").Append(window.Descriptor);
                sb.AppendLine(");");
            }

            AppendEditorGizmos(sb, scan);
            AppendEditorOverlays(sb, scan);
            AppendEditorSettingsPages(sb, scan);
            AppendEditorTools(sb, scan);
            AppendEditorImporters(sb, scan);
            foreach (EditorComponentEditorModel editor in scan.ComponentEditors)
            {
                sb.Append(TableCall(editor))
                    .Append("ComponentEditor(")
                    .Append(SymbolDisplay.FormatLiteral(editor.ComponentType, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(editor.TypeName, true))
                    .Append(", static () => new ")
                    .Append(editor.CodeName)
                    .Append("(), ")
                    .Append(editor.SupportsMultiEdit ? "true" : "false")
                    .AppendLine(");");
            }

            AppendFieldDrawers(sb, scan);
            AppendEditorProcessors(sb, scan);
            AppendEditorGraphExtensions(sb, scan);
            AppendRouteRegistrations(sb, scan);
            sb.AppendLine("        }");
            AppendRouteArguments(sb, scan);
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }
    }
}
