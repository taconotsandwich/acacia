using Acacia.Engine;

namespace Acacia.Editor.UI;

public readonly record struct UiDocumentId(Guid Value)
{
    public bool IsEmpty => Value == Guid.Empty;

    public static UiDocumentId Empty => default;

    public override string ToString() => IsEmpty ? string.Empty : Value.ToString();
}

public readonly record struct UiElementRef(UiDocumentId Document, uint Index)
{
    public bool IsEmpty => Document.IsEmpty;
}

public enum UiDocumentChangeKind
{
    Opened,
    Saved,
    Closed,
    StructureChanged,
    AttributeChanged,
    StyleChanged,
    TextChanged,
}

public sealed record UiDocumentInfo(
    UiDocumentId Id,
    string Path,
    string Name,
    bool IsDirty);

public sealed record UiElementInfo(
    UiElementRef Element,
    string Tag,
    string? Id,
    IReadOnlyList<string> Classes,
    IReadOnlyDictionary<string, string> Attributes,
    string? Text,
    IReadOnlyList<UiElementRef> Children);

public sealed record UiDocumentTree(
    UiDocumentInfo Document,
    UiElementRef Root,
    IReadOnlyList<UiElementInfo> Elements);

public sealed record UiDocumentChangeEvent(
    UiDocumentChangeKind Kind,
    UiDocumentId Document,
    UiElementRef Element,
    string Name);

public sealed record HtmlCommandContext(
    string Name,
    IReadOnlyDictionary<string, string> Arguments);

/// <summary>Open HTML/CSS UI documents authored for Acacia UI.</summary>
public sealed class EditorUiDocument
{
    public EditorUiDocument(UiDocumentId id)
    {
        Id = id;
    }

    public UiDocumentId Id { get; }

    public UiDocumentInfo Info => EditorApi.NotReady<UiDocumentInfo>(EditorApi.Arg("id", Id));

    public UiDocumentTree Tree => EditorApi.NotReady<UiDocumentTree>(EditorApi.Arg("id", Id));

    public void Save() => EditorApi.NotReady(EditorApi.Arg("id", Id));

    public void SaveAs(string path) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("path", path));

    public void Close() => EditorApi.NotReady(EditorApi.Arg("id", Id));
}

public static class EditorUiDocuments
{
    public static event Action<UiDocumentChangeEvent>? Changed;

    public static IReadOnlyList<EditorUiDocument> OpenDocuments =>
        EditorApi.NotReady<IReadOnlyList<EditorUiDocument>>();

    public static EditorUiDocument Open(string path) =>
        EditorApi.NotReady<EditorUiDocument>(EditorApi.Arg("path", path));

    public static EditorUiDocument ParseHtml(string html, string name = "Untitled") =>
        EditorApi.NotReady<EditorUiDocument>(
            EditorApi.Arg("html", html),
            EditorApi.Arg("name", name));

    public static string SerializeHtml(UiDocumentId document) =>
        EditorApi.NotReady<string>(EditorApi.Arg("document", document));

    public static UiDocumentTree GetTree(UiDocumentId document) =>
        EditorApi.NotReady<UiDocumentTree>(EditorApi.Arg("document", document));

    public static UiElementRef? Query(UiDocumentId document, string selector) =>
        EditorApi.NotReady<UiElementRef?>(
            EditorApi.Arg("document", document),
            EditorApi.Arg("selector", selector));

    public static IReadOnlyList<UiElementRef> QueryAll(UiDocumentId document, string selector) =>
        EditorApi.NotReady<IReadOnlyList<UiElementRef>>(
            EditorApi.Arg("document", document),
            EditorApi.Arg("selector", selector));

    public static UiElementInfo GetElement(UiElementRef element) =>
        EditorApi.NotReady<UiElementInfo>(EditorApi.Arg("element", element));

    public static string? GetText(UiElementRef element) =>
        EditorApi.NotReady<string?>(EditorApi.Arg("element", element));

    public static void SetText(UiElementRef element, string text) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("text", text));

    public static string? GetAttribute(UiElementRef element, string name) =>
        EditorApi.NotReady<string?>(
            EditorApi.Arg("element", element),
            EditorApi.Arg("name", name));

    public static void SetAttribute(UiElementRef element, string name, string value) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("name", name),
            EditorApi.Arg("value", value));

    public static void RemoveAttribute(UiElementRef element, string name) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("name", name));

    public static void AddClass(UiElementRef element, string className) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("className", className));

    public static void RemoveClass(UiElementRef element, string className) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("className", className));

    public static string? GetStyle(UiElementRef element, string property) =>
        EditorApi.NotReady<string?>(
            EditorApi.Arg("element", element),
            EditorApi.Arg("property", property));

    public static void SetStyle(UiElementRef element, string property, string value) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("property", property),
            EditorApi.Arg("value", value));

    public static void RemoveStyle(UiElementRef element, string property) =>
        EditorApi.NotReady(
            EditorApi.Arg("element", element),
            EditorApi.Arg("property", property));

    public static AssetId CreateAsset(EditorUiDocument document, string path) =>
        EditorApi.NotReady<AssetId>(
            EditorApi.Arg("document", document),
            EditorApi.Arg("path", path));

    internal static void RaiseChanged(UiDocumentChangeEvent changed) => Changed?.Invoke(changed);
}

/// <summary>HTML-backed editor panel bridge for custom editor UI.</summary>
public sealed class EditorWindowHtml
{
    public EditorWindowHtml(string windowId)
    {
        WindowId = windowId;
    }

    public string WindowId { get; }

    public void LoadHtml(string path) =>
        EditorApi.NotReady(
            EditorApi.Arg("windowId", WindowId),
            EditorApi.Arg("path", path));

    public void SetHtml(string html) =>
        EditorApi.NotReady(
            EditorApi.Arg("windowId", WindowId),
            EditorApi.Arg("html", html));

    public void SetStyleSheet(string css) =>
        EditorApi.NotReady(
            EditorApi.Arg("windowId", WindowId),
            EditorApi.Arg("css", css));

    public string CallJs(string functionName, IReadOnlyDictionary<string, string> arguments) =>
        EditorApi.NotReady<string>(
            EditorApi.Arg("windowId", WindowId),
            EditorApi.Arg("functionName", functionName),
            EditorApi.Arg("arguments", arguments));

    public void BindCommand(string name, Action<HtmlCommandContext> handler) =>
        EditorApi.NotReady(
            EditorApi.Arg("windowId", WindowId),
            EditorApi.Arg("name", name),
            EditorApi.Arg("handler", handler));
}
