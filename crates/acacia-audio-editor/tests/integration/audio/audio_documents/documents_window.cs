using System.Text;
using Acacia.Editor;
using Acacia.Editor.Assets;
using Acacia.Editor.Undo;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

// The same authoring flow as the package's Rust window, through the public
// managed API, so both are held to the same behavior of the host routes.
[EditorWindow(
    "fixture.audio-documents",
    Title = "Audio Documents",
    Category = "Tools",
    Dock = DockArea.Right,
    Opens = new[]
    {
        "acacia.audio.audioevent|acaciadata|0",
        "acacia.audio.audiosnapshot|acaciadata|0",
        "acacia.audio.audiostategroup|acaciadata|0",
        "acacia.audio.audiosurfacematerial|acaciadata|0",
        "acacia.audio.audioconversionprofile|acaciadata|0",
    })]
public sealed class AudioDocumentsWindow : EditorWindow
{
    private EditorGui? gui;
    private string newName = "";
    private AssetId? asset;
    private string path = "";
    private string saved = "";
    private string? draft;
    private string revision = "";
    private bool conflict;
    private string diagnostics = "";

    protected override void CreateGUI(EditorGui gui)
    {
        this.gui = gui;
        gui.Load("assets/editor/AudioDocuments.html");
        gui.OnAction("audio-new-name", action =>
        {
            if (action.Is(UiEventId.Change) && action.Payload is UiActionPayload.Value { Data: UiValue.Text text }) newName = text.Value;
        });
        gui.OnAction("audio-source-text", action =>
        {
            if (action.Is(UiEventId.Change) && action.Payload is UiActionPayload.Value { Data: UiValue.Text text })
            {
                diagnostics = "";
                draft = text.Value == saved ? null : text.Value;
                Present(false);
            }
        });
        OnClick("audio-new-event", () => Create(
            $"type = \"acacia.audio.audioevent\"\nname = \"{newName}\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\n\n[instrument]\ntype = \"programmer\"\nname = \"{newName}\"\n"));
        OnClick("audio-new-snapshot", () => Create(
            $"type = \"acacia.audio.audiosnapshot\"\nname = \"{newName}\"\npriority = 128\nfade_in_seconds = 0.0\nfade_out_seconds = 0.0\n"));
        OnClick("audio-doc-save", Save);
        OnClick("audio-doc-reload", Reload);
        OnClick("audio-doc-undo", Undo);
        OnClick("audio-doc-redo", Redo);
        OnClick("audio-doc-close", CloseDocument);
    }

    protected override void OnAssetOpened(string assetId, string path) =>
        Open(AssetId.Parse(assetId), path);

    private void OnClick(string id, Action run) =>
        gui!.OnAction(id, action =>
        {
            if (!action.Is(UiEventId.Click)) return;
            run();
            Present(true);
        });

    private void Create(string template)
    {
        var target = $"assets/audio/{newName.Trim()}.acaciadata";
        Attempt(() => Open(
            EditorAssets.WriteBytes(target, Encoding.UTF8.GetBytes(template), "New Audio Document"),
            target));
    }

    private void Open(AssetId id, string target)
    {
        asset = id;
        path = target;
        Reload();
        Present(true);
    }

    private void Save()
    {
        if (asset is not { } id || draft is not { } text)
        {
            diagnostics = "";
            return;
        }
        Attempt(() =>
        {
            if (conflict || EditorAssets.GetSourceRevision(id) != revision)
            {
                conflict = true;
                diagnostics = $"error: '{path}' changed outside this editor. Reload to take the file as it stands.";
                return;
            }
            EditorAssets.WriteBytes(path, Encoding.UTF8.GetBytes(text), $"Save {path}");
            saved = text;
            draft = null;
            revision = EditorAssets.GetSourceRevision(id);
            diagnostics = "";
        });
    }

    private void Reload()
    {
        if (asset is not { } id) return;
        Attempt(() =>
        {
            saved = Encoding.UTF8.GetString(EditorAssets.ReadBytes(id));
            revision = EditorAssets.GetSourceRevision(id);
            draft = null;
            conflict = false;
            diagnostics = "";
        });
    }

    private void Undo()
    {
        if (draft is not null)
        {
            draft = null;
            diagnostics = "";
            return;
        }
        Attempt(() =>
        {
            EditorUndo.Undo();
            Reload();
        });
    }

    private void Redo()
    {
        if (draft is not null)
        {
            diagnostics = "warning: Save or undo the unsaved edit before redoing.";
            return;
        }
        Attempt(() =>
        {
            EditorUndo.Redo();
            Reload();
        });
    }

    private void CloseDocument()
    {
        asset = null;
        path = "";
        saved = "";
        draft = null;
        conflict = false;
        diagnostics = "";
    }

    private void Attempt(Action run)
    {
        try
        {
            run();
        }
        catch (InvalidOperationException error)
        {
            diagnostics = $"error: {error.Message}";
        }
    }

    private void Present(bool withText)
    {
        var presentation = gui!.Presentation;
        void Show(string id, string value)
        {
            if (presentation.TryFindElement(id, out var element)) presentation.TrySetText(element, value);
        }
        if (withText) Show("audio-source-text", draft ?? saved);
        Show("audio-doc-status", asset is null ? "" : conflict ? "Conflict" : draft is not null ? "Unsaved changes" : "Saved");
        Show("audio-doc-diagnostics", diagnostics);
        gui.RequestRepaint();
    }
}
