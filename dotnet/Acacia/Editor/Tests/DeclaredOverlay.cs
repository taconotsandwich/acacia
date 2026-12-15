using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

[Overlay(Id, Title = "Declared Overlay", DefaultDisplay = true)]
public sealed class DeclaredOverlay : EditorOverlay
{
    public const string Id = "acacia.tests.declared-overlay";
    public const string Document = "assets/editor/DeclaredOverlay.html";

    public static List<string> Events { get; } = new();

    protected override void OnCreated(Viewport viewport) => Events.Add("created " + viewport.Id.Value);

    protected override void CreatePanelContent(EditorGui gui)
    {
        Events.Add("panel " + Viewport.Id.Value);
        gui.Load(Document);
    }

    protected override void OnWillBeDestroyed() => Events.Add("destroyed " + Viewport.Id.Value);
}
