using Acacia.Editor.UI;
using Acacia.UI;

namespace Acacia.Editor;

internal sealed class ManagedEditorUiHost
{
    private const string OpenPanelsApi = "Acacia.Editor.UI.EditorPanels.OpenPanels";
    private const string OpenApi = "Acacia.Editor.UI.EditorPanels.Open";
    private const string OpenDocumentApi = "Acacia.Editor.UI.EditorPanels.OpenDocument";
    private const string ParseDocumentApi = "Acacia.Editor.UI.EditorPanels.ParseDocument";
    private const string RegisterApi = "Acacia.Editor.UI.EditorPanels.Register";
    private const string ActiveStyleSheetApi = "Acacia.Editor.UI.EditorTheme.ActiveStyleSheet";
    private const string GetVariableApi = "Acacia.Editor.UI.EditorTheme.GetVariable";
    private const string SetVariableApi = "Acacia.Editor.UI.EditorTheme.SetVariable";

    private readonly Dictionary<string, ManagedPanelRegistration> registrations = new(StringComparer.Ordinal);
    private readonly Dictionary<string, UiPanel> openPanels = new(StringComparer.Ordinal);
    private readonly Dictionary<string, string> themeVariables = new(StringComparer.Ordinal);
    private StyleSheet activeStyleSheet = new(string.Empty);

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                OpenPanelsApi => EditorHostResponse.Success(OpenPanels()),
                OpenApi => Open(request),
                OpenDocumentApi => OpenDocument(request),
                ParseDocumentApi => ParseDocument(request),
                RegisterApi => Register(request),
                ActiveStyleSheetApi => ActiveStyleSheet(request),
                GetVariableApi => GetVariable(request),
                SetVariableApi => SetVariable(request),
                _ => EditorHostResponse.Success(),
            };
        }
        catch (ArgumentException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
            return true;
        }
        catch (Exception ex) when (ex is InvalidOperationException or IOException)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.HostFailure, ex.Message);
            return true;
        }

        return request.Api is OpenPanelsApi
            or OpenApi
            or OpenDocumentApi
            or ParseDocumentApi
            or RegisterApi
            or ActiveStyleSheetApi
            or GetVariableApi
            or SetVariableApi;
    }

    private IReadOnlyList<UiPanel> OpenPanels() =>
        openPanels
            .OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .Select(entry => entry.Value)
            .ToArray();

    private EditorHostResponse Open(EditorHostRequest request)
    {
        var id = RequiredArgument<string>(request, "id");
        if (openPanels.TryGetValue(id, out var existing))
        {
            return EditorHostResponse.Success(existing);
        }

        if (!registrations.TryGetValue(id, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No editor UI panel is registered with id '{id}'.");
        }

        var panel = registration.Factory();
        openPanels[id] = panel;
        RaiseChanged(panel, panel.Root, id);
        return EditorHostResponse.Success(panel);
    }

    private EditorHostResponse OpenDocument(EditorHostRequest request)
    {
        var path = RequiredArgument<string>(request, "path");
        var panel = new UiPanel { Document = UiDocument.Load(path) };
        openPanels[path] = panel;
        RaiseChanged(panel, panel.Root, path);
        return EditorHostResponse.Success(panel);
    }

    private EditorHostResponse ParseDocument(EditorHostRequest request)
    {
        var markup = RequiredArgument<string>(request, "markup");
        var name = OptionalArgument<string>(request, "name") ?? "Untitled";
        var panel = new UiPanel { Document = UiDocument.Parse(markup) };
        openPanels[name] = panel;
        RaiseChanged(panel, panel.Root, name);
        return EditorHostResponse.Success(panel);
    }

    private EditorHostResponse Register(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<EditorPanelDescriptor>(request, "descriptor");
        var factory = RequiredArgument<Func<UiPanel>>(request, "factory");
        if (string.IsNullOrWhiteSpace(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                "Editor panel descriptor id must not be empty.");
        }

        if (registrations.ContainsKey(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"An editor UI panel is already registered with id '{descriptor.Id}'.");
        }

        registrations[descriptor.Id] = new ManagedPanelRegistration(descriptor, factory);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse ActiveStyleSheet(EditorHostRequest request)
    {
        if (request.Arguments.TryGetValue("value", out var value))
        {
            activeStyleSheet = CastArgument<StyleSheet>(request.Api, "value", value);
            RebuildThemeVariables(activeStyleSheet);
            return EditorHostResponse.Success();
        }

        return EditorHostResponse.Success(activeStyleSheet);
    }

    private EditorHostResponse GetVariable(EditorHostRequest request)
    {
        var name = RequiredArgument<string>(request, "name");
        return themeVariables.TryGetValue(name, out var value)
            ? EditorHostResponse.Success(value)
            : EditorHostResponse.Success(string.Empty);
    }

    private EditorHostResponse SetVariable(EditorHostRequest request)
    {
        var name = RequiredArgument<string>(request, "name");
        var value = RequiredArgument<string>(request, "value");
        themeVariables[name] = value;
        activeStyleSheet = BuildThemeStyleSheet();
        return EditorHostResponse.Success();
    }

    private void RebuildThemeVariables(StyleSheet styleSheet)
    {
        themeVariables.Clear();
        foreach (var rule in styleSheet.Rules)
        {
            foreach (var declaration in rule.Declarations)
            {
                if (declaration.Key.StartsWith("--", StringComparison.Ordinal))
                {
                    themeVariables[declaration.Key] = declaration.Value;
                }
            }
        }
    }

    private StyleSheet BuildThemeStyleSheet()
    {
        var declarations = string.Join(
            " ",
            themeVariables
                .OrderBy(entry => entry.Key, StringComparer.Ordinal)
                .Select(entry => $"{entry.Key}: {entry.Value};"));
        return new StyleSheet($":root {{ {declarations} }}");
    }

    private static void RaiseChanged(UiPanel panel, VisualElement element, string name) =>
        EditorPanels.RaiseChanged(new UiDocumentChangeEvent(panel.Document, element, name));

    private static T RequiredArgument<T>(EditorHostRequest request, string name)
    {
        if (!request.Arguments.TryGetValue(name, out var value))
        {
            throw new ArgumentException($"Editor host route '{request.Api}' requires argument '{name}'.");
        }

        return CastArgument<T>(request.Api, name, value);
    }

    private static T? OptionalArgument<T>(EditorHostRequest request, string name)
    {
        if (!request.Arguments.TryGetValue(name, out var value) || value is null)
        {
            return default;
        }

        return CastArgument<T>(request.Api, name, value);
    }

    private static T CastArgument<T>(string api, string name, object? value)
    {
        if (value is T typed)
        {
            return typed;
        }

        throw new ArgumentException(
            $"Editor host route '{api}' expected argument '{name}' to be {typeof(T).FullName}.");
    }

    private sealed record ManagedPanelRegistration(
        EditorPanelDescriptor Descriptor,
        Func<UiPanel> Factory);
}
