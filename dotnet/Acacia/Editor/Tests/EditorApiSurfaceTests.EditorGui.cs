using System.Reflection;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    private const string GuiWindowId = "acacia.tests.gui-window";

    [Fact]
    public void EditorWindow_CreateGui_LoadsTheDocumentItsOpenWindowPresents()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport, () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            RegisterGuiWindow();
            Assert.Empty(host.Windows.GetOpenWindowContents());

            EditorWindows.Open<GuiWindow>();

            var content = Assert.Single(host.Windows.GetOpenWindowContents(), entry => entry.Key == GuiWindowId).Value;
            Assert.Equal("Editor/Palette.html", content.Document);
            Assert.Equal(0ul, content.Repaints);
            Assert.NotEqual(0ul, content.Instance);
            EditorWindowRegistry.Close(GuiWindowId);
            Assert.Empty(host.Windows.GetOpenWindowContents());
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void EditorGui_RequestRepaint_CountsForItsOpenWindowInTheManagedHost()
    {
        var transport = new RecordingTransport();
        var host = new NativeEditorHost(transport, () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            RegisterGuiWindow();
            EditorWindows.Open<GuiWindow>();
            var window = GuiWindow.Last!;

            window.Gui!.RequestRepaint();
            window.Repaint();

            Assert.Equal(2ul, host.Windows.GetOpenWindowContents()[GuiWindowId].Repaints);
            window.Close();
            window.Repaint();
            Assert.Empty(host.Windows.GetOpenWindowContents());
        }

        Assert.Empty(transport.RequestJsons);
    }

    [Fact]
    public void EditorGui_Actions_ReachTheHandlersOfTheirAuthoredIdInOrder()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            RegisterGuiWindow();
            EditorWindows.Open<GuiWindow>();
            var window = GuiWindow.Last!;
            window.Gui!.OnAction("apply", action => window.Handled.Add("second:" + action.EventType));

            Assert.True(host.Windows.DispatchAction(GuiWindowId, Click("apply")));
            Assert.True(host.Windows.DispatchAction(GuiWindowId, Click("unhandled")));
            Assert.False(host.Windows.DispatchAction("acacia.tests.closed", Click("apply")));

            Assert.Equal(new[] { "first:click", "second:click" }, window.Handled);
        }
    }

    [Fact]
    public void EditorGui_Load_AcceptsOnlyProjectRelativeDocuments()
    {
        var gui = new EditorGui(() => { }, () => { });

        foreach (
            var path in new[]
            {
                "",
                " ",
                "/Editor/Palette.html",
                "Editor/../Palette.html",
                "Editor\\Palette.html",
                "Editor//Palette.html",
                "./Editor/Palette.html",
            }
        )
        {
            Assert.ThrowsAny<ArgumentException>(() => gui.Load(path));
        }

        Assert.Null(gui.DocumentPath);
        gui.Load("Editor/Tools/Palette.html");
        Assert.Equal("Editor/Tools/Palette.html", gui.DocumentPath);
        Assert.Throws<ArgumentException>(() => gui.OnAction(" ", _ => { }));
        Assert.Throws<ArgumentNullException>(() => gui.OnAction("apply", null!));
    }

    [Theory]
    [InlineData("package://acacia-terrain/Point.html")]
    [InlineData("package://acacia-tilemap3d/Editor/Palette.html")]
    public void EditorGui_Load_PresentsEmbeddedPackageDocuments(string document)
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            RegisterGuiWindow();
            EditorWindows.Open<GuiWindow>();
            GuiWindow.Last!.Gui!.Load(document);

            Assert.Equal(document, host.Windows.GetOpenWindowContents()[GuiWindowId].Document);
            EditorWindowRegistry.Close(GuiWindowId);
        }
    }

    [Theory]
    [InlineData("package:///Point.html")]
    [InlineData("package://Acacia-terrain/Point.html")]
    [InlineData("package://acacia_terrain/Point.html")]
    [InlineData("package://acacia-terrain/")]
    [InlineData("package://acacia-terrain/../Point.html")]
    [InlineData("package://acacia-terrain/Editor//Point.html")]
    [InlineData("package://acacia-terrain/Editor/./Point.html")]
    [InlineData("package://acacia-terrain/Editor\\Point.html")]
    public void EditorGui_Load_RejectsInvalidPackagePathsWithoutReplacingTheDocument(string document)
    {
        var gui = new EditorGui(() => { }, () => { });
        gui.Load("Editor/Palette.html");

        Assert.Throws<ArgumentException>(() => gui.Load(document));
        Assert.Equal("Editor/Palette.html", gui.DocumentPath);
    }

    [Fact]
    public void EditorGui_Document_ExposesEditorSurfaceTypesWithoutUnsupportedMembers()
    {
        var docType = typeof(EditorGui).GetProperty(nameof(EditorGui.Document))!.PropertyType;
        Assert.Equal("Acacia.Editor", docType.Namespace);
        Assert.Equal("EditorDocument", docType.Name);

        foreach (
            var forbidden in new[]
            {
                "ActiveElement",
                "QuerySelector",
                "QuerySelectorAll",
                "ElementFromPoint",
                "GetBinding",
                "GetCollectionCount",
                "FindCollectionItem",
                "FocusCollectionItem",
                "MoveFocus",
            }
        )
        {
            Assert.Empty(docType.GetMember(forbidden, BindingFlags.Instance | BindingFlags.Public));
        }

        var elementType = docType.GetMethod("GetElementById")!.ReturnType;
        Assert.Equal("Acacia.Editor", elementType.Namespace);
        Assert.Equal("EditorElement", elementType.Name);
        Assert.False(typeof(Node).IsAssignableFrom(elementType));
        Assert.DoesNotContain(elementType.GetProperties(), property => property.CanWrite && !property.CanRead);

        foreach (
            var forbidden in new[]
            {
                "QuerySelector",
                "QuerySelectorAll",
                "TagName",
                "Id",
                "ParentElement",
                "TextContent",
                "GetAttribute",
                "HasAttribute",
                "CheckVisibility",
                "Hidden",
                "Disabled",
                "Enabled",
                "Value",
                "ValueAsNumber",
                "Checked",
                "ReadOnly",
                "InputMode",
                "Expanded",
                "SelectedIndex",
                "SelectedKey",
                "SelectedKeys",
                "TextSelection",
                "GetTreeExpanded",
                "GetState",
                "Image",
                "AddEventListener",
                "RemoveEventListener",
                "DispatchEvent",
            }
        )
        {
            Assert.Empty(elementType.GetMember(forbidden, BindingFlags.Instance | BindingFlags.Public));
        }

        var classListType = elementType.GetProperty("ClassList")!.PropertyType;
        Assert.Equal("Acacia.Editor", classListType.Namespace);
        Assert.Equal("EditorClassList", classListType.Name);
        Assert.Empty(classListType.GetMember("Contains", BindingFlags.Instance | BindingFlags.Public));
        Assert.Empty(classListType.GetMember("Toggle", BindingFlags.Instance | BindingFlags.Public));

        var styleType = elementType.GetProperty("Style")!.PropertyType;
        Assert.Equal("Acacia.Editor", styleType.Namespace);
        Assert.Equal("EditorStyleDeclaration", styleType.Name);
        Assert.Empty(styleType.GetMember("GetPropertyValue", BindingFlags.Instance | BindingFlags.Public));
        Assert.Equal(typeof(void), styleType.GetMethod("SetProperty")!.ReturnType);
        Assert.Equal(typeof(void), styleType.GetMethod("RemoveProperty")!.ReturnType);

        Assert.Equal(typeof(UIDocumentInstanceId), docType.GetProperty("DocumentInstance")!.PropertyType);
        foreach (
            var method in new[]
            {
                "SetBinding",
                "ApplyBindings",
                "ReplaceCollection",
                "ApplyCollectionDiff",
                "ClearFocus",
            }
        )
        {
            Assert.Equal(typeof(void), docType.GetMethod(method)!.ReturnType);
        }

        foreach (
            var method in new[]
            {
                "SetScrollOffset",
                "SetTextContent",
                "SetAttribute",
                "RemoveAttribute",
                "SetHidden",
                "SetEnabled",
                "SetDisabled",
                "SetValue",
                "SetValueAsNumber",
                "SetChecked",
                "SetReadOnly",
                "SetInputMode",
                "SetExpanded",
                "SetSelectedIndex",
                "SetSelectedKey",
                "SetSelectedKeys",
                "SetTextSelection",
                "ReplaceSelection",
                "SetTextRanges",
                "SetTreeExpanded",
                "SetState",
                "ReplaceDrawList",
                "Focus",
                "Blur",
                "ShowModal",
                "Close",
                "ShowPopover",
                "HidePopover",
                "TogglePopover",
                "ScrollIntoView",
            }
        )
        {
            Assert.Equal(typeof(void), elementType.GetMethod(method)!.ReturnType);
        }

        var setImageMethods = elementType
            .GetMethods(BindingFlags.Instance | BindingFlags.Public)
            .Where(method => method.Name == "SetImage")
            .ToArray();
        Assert.Equal(2, setImageMethods.Length);
        Assert.All(setImageMethods, method => Assert.Equal(typeof(void), method.ReturnType));
        Assert.NotNull(elementType.GetMethod("SetImage", [typeof(UIImage)]));
        Assert.NotNull(elementType.GetMethod("SetImage", [typeof(EditorImage)]));

        foreach (var method in new[] { "Add", "Remove", "Set", "Replace" })
        {
            Assert.Equal(typeof(void), classListType.GetMethod(method)!.ReturnType);
        }
    }

    [Fact]
    public void EditorGui_Mounted_And_IsMounted_ArePublicAndReplacePresented()
    {
        var docType = typeof(EditorGui).GetProperty(nameof(EditorGui.Document))!.PropertyType;
        var mounted = typeof(EditorGui).GetEvent("Mounted", BindingFlags.Instance | BindingFlags.Public);
        Assert.NotNull(mounted);
        Assert.Equal(typeof(Action<>).MakeGenericType(docType), mounted!.EventHandlerType);

        var isMounted = typeof(EditorGui).GetProperty("IsMounted", BindingFlags.Instance | BindingFlags.Public);
        Assert.NotNull(isMounted);
        Assert.Equal(typeof(bool), isMounted!.PropertyType);

        const BindingFlags AnyInstance = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        Assert.Null(typeof(EditorGui).GetEvent("Presented", AnyInstance));
        Assert.Null(typeof(EditorGui).GetProperty("IsPresented", AnyInstance));
    }

    [Fact]
    public void EditorDocument_ThrowsRemounted_AfterNewCanvas()
    {
        const ulong canvas1 = (1UL << 32) | 1UL;
        const ulong canvas2 = (1UL << 32) | 2UL;
        var gui = new EditorGui(() => { }, () => { });
        var session = new EditorSurfaceSession(gui);
        session.PresentAndDispatch(canvas1, events: null, "test", () => true, documentInstance: 10);
        var first = gui.Document;
        var element = new EditorElement(first, new Element(new Entity(canvas1), new Entity((1UL << 32) | 5UL)));

        session.PresentAndDispatch(canvas2, events: null, "test", () => true, documentInstance: 11);
        Assert.NotSame(first, gui.Document);
        Assert.False(first.IsMounted);
        Assert.Equal(new UIDocumentInstanceId(10), first.DocumentInstance);
        Assert.Equal(new UIDocumentInstanceId(11), gui.Document.DocumentInstance);

        AssertRemounted(first, element);
    }

    [Fact]
    public void EditorDocument_Mounted_FiresOncePerDocumentAndSkipsInstanceZero()
    {
        const ulong canvas = (1UL << 32) | 1UL;
        var gui = new EditorGui(() => { }, () => { });
        var session = new EditorSurfaceSession(gui);
        var mounted = new List<EditorDocument>();
        gui.Mounted += mounted.Add;

        session.PresentAndDispatch(canvas, events: null, "test", () => true, documentInstance: 0);
        Assert.Empty(mounted);
        Assert.False(gui.IsMounted);
        Assert.Throws<InvalidOperationException>(() => _ = gui.Document);

        session.PresentAndDispatch(canvas, events: null, "test", () => true, documentInstance: 10);
        Assert.Single(mounted);
        Assert.True(gui.IsMounted);
        var first = gui.Document;
        Assert.True(first.IsMounted);
        Assert.Same(mounted[0], first);
        Assert.Equal(new UIDocumentInstanceId(10), first.DocumentInstance);
        var element = new EditorElement(first, new Element(new Entity(canvas), new Entity((1UL << 32) | 5UL)));

        session.PresentAndDispatch(canvas, events: null, "test", () => true, documentInstance: 10);
        Assert.Single(mounted);
        Assert.Same(first, gui.Document);

        session.PresentAndDispatch(canvas, events: null, "test", () => true, documentInstance: 11);
        Assert.Equal(2, mounted.Count);
        var second = gui.Document;
        Assert.NotSame(first, second);
        Assert.Same(mounted[1], second);
        Assert.Equal(new UIDocumentInstanceId(11), second.DocumentInstance);
        Assert.False(first.IsMounted);
        Assert.Equal(new UIDocumentInstanceId(10), first.DocumentInstance);
        AssertRemounted(first, element);

        session.PresentAndDispatch(canvas, events: null, "test", () => true, documentInstance: 0);
        Assert.Equal(2, mounted.Count);
        Assert.False(gui.IsMounted);
        Assert.Throws<InvalidOperationException>(() => _ = gui.Document);
        Assert.False(second.IsMounted);
        Assert.Equal(new UIDocumentInstanceId(11), second.DocumentInstance);
        var error = Assert.Throws<InvalidOperationException>(() => second.GetElement(default));
        Assert.Contains("remounted", error.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void EditorGui_IsMounted_AgreesWithDocument_WhenSurfaceUnmounts()
    {
        const ulong canvas = (1UL << 32) | 3UL;
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            RegisterGuiWindow();
            EditorWindows.Open<GuiWindow>();
            var gui = GuiWindow.Last!.Gui!;
            Assert.False(gui.IsMounted);

            host.Windows.Present(
                new Dictionary<string, ulong> { [GuiWindowId] = canvas },
                events: null,
                new Dictionary<string, ulong> { [canvas.ToString()] = 10 }
            );
            var doc = gui.Document;
            Assert.True(gui.IsMounted);
            Assert.True(doc.IsMounted);

            host.Windows.Present(new Dictionary<string, ulong>(), events: null, new Dictionary<string, ulong>());
            Assert.False(gui.IsMounted);
            Assert.False(doc.IsMounted);
            Assert.Throws<InvalidOperationException>(() => _ = gui.Document);
            var error = Assert.Throws<InvalidOperationException>(() => doc.GetElement(default));
            Assert.Contains("remounted", error.Message, StringComparison.OrdinalIgnoreCase);
            EditorWindowRegistry.Close(GuiWindowId);
        }
    }

    [Fact]
    public void PresentPayloads_RefuseMissingDocumentInstances()
    {
        Assert.Throws<System.Text.Json.JsonException>(() =>
            EditorPluginBootstrap.DecodePresentWindows("""{"canvases":{"w":1}}""")
        );
        Assert.Throws<ArgumentException>(() =>
            EditorPluginBootstrap.DecodePresentWindows("""{"canvases":{"w":1},"instances":null}""")
        );
        Assert.Throws<System.Text.Json.JsonException>(() =>
            EditorPluginBootstrap.DecodePresentOverlays("""{"canvases":{"world":{"o":1}}}""")
        );
        Assert.Throws<ArgumentException>(() =>
            EditorPluginBootstrap.DecodePresentOverlays("""{"canvases":{"world":{"o":1}},"instances":null}""")
        );
        Assert.Throws<System.Text.Json.JsonException>(() =>
            EditorPluginBootstrap.DecodePresentSettingsPage("""{"instance":1,"canvas":2}""")
        );
    }

    private static void AssertRemounted(EditorDocument doc, EditorElement element)
    {
        static void ThrowsRemounted(Action action)
        {
            var error = Assert.Throws<InvalidOperationException>(action);
            Assert.Contains("remounted", error.Message, StringComparison.OrdinalIgnoreCase);
        }

        ThrowsRemounted(() => _ = doc.Root);
        ThrowsRemounted(() => doc.GetElement(default));
        ThrowsRemounted(() => doc.GetElementById("title"));
        ThrowsRemounted(() => doc.ResolveState("armed"));
        ThrowsRemounted(() => doc.SetBinding(UIBindingId.FromName("caption"), new UIValue.Text("x")));
        ThrowsRemounted(() => doc.ApplyBindings([]));
        ThrowsRemounted(() => doc.ReplaceCollection(UICollectionId.FromName("rows"), []));
        ThrowsRemounted(() => doc.ApplyCollectionDiff(UICollectionId.FromName("rows"), []));
        ThrowsRemounted(() => doc.ClearFocus());

        ThrowsRemounted(() => element.GetBoundingClientRect());
        ThrowsRemounted(() => _ = element.ScrollOffset);
        ThrowsRemounted(() => element.SetScrollOffset(default));
        ThrowsRemounted(() => element.SetTextContent("x"));
        ThrowsRemounted(() => element.SetAttribute("a", "b"));
        ThrowsRemounted(() => element.RemoveAttribute("a"));
        ThrowsRemounted(() => element.SetHidden(true));
        ThrowsRemounted(() => element.SetEnabled(false));
        ThrowsRemounted(() => element.SetDisabled(true));
        ThrowsRemounted(() => element.SetValue("x"));
        ThrowsRemounted(() => element.SetValueAsNumber(1.0));
        ThrowsRemounted(() => element.SetChecked(true));
        ThrowsRemounted(() => element.SetReadOnly(true));
        ThrowsRemounted(() => element.SetInputMode("text"));
        ThrowsRemounted(() => element.SetExpanded(true));
        ThrowsRemounted(() => element.SetSelectedIndex(0));
        ThrowsRemounted(() => element.SetSelectedKey(null));
        ThrowsRemounted(() => element.SetSelectedKeys([]));
        ThrowsRemounted(() => element.SetTextSelection(0, 0));
        ThrowsRemounted(() => element.ReplaceSelection("x"));
        ThrowsRemounted(() => element.SetTextRanges([]));
        ThrowsRemounted(() => element.SetTreeExpanded(new(UICollectionKeyKind.Integer, 1, string.Empty), true));
        ThrowsRemounted(() => element.SetState("armed", true));
        ThrowsRemounted(() => element.ReplaceDrawList([]));
        ThrowsRemounted(() => element.SetImage(UIImage.Empty));
        ThrowsRemounted(() => element.SetImage((EditorImage?)null));
        ThrowsRemounted(() => element.Focus());
        ThrowsRemounted(() => element.Blur());
        ThrowsRemounted(() => element.ShowModal());
        ThrowsRemounted(() => element.Close());
        ThrowsRemounted(() => element.ShowPopover());
        ThrowsRemounted(() => element.HidePopover());
        ThrowsRemounted(() => element.TogglePopover());
        ThrowsRemounted(() => element.ScrollIntoView());
        ThrowsRemounted(() => element.ClassList.Add("a"));
        ThrowsRemounted(() => element.ClassList.Remove("a"));
        ThrowsRemounted(() => element.ClassList.Set("a", true));
        ThrowsRemounted(() => element.ClassList.Replace("a", "b"));
        ThrowsRemounted(() => element.Style.SetProperty("color", "red"));
        ThrowsRemounted(() => element.Style.RemoveProperty("color"));
    }

    private static void RegisterGuiWindow() =>
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor(GuiWindowId, "Gui Window", "Tests", DockArea.Right),
            () => new GuiWindow()
        );

    private static UIEvent Click(string authoredId) =>
        new(
            new UIEventInit(
                EventType: "click",
                Target: Element.FromWire((1UL << 32) | 1UL),
                CurrentTarget: Element.FromWire((1UL << 32) | 1UL),
                DispatchPhase: UIDispatchPhase.Target,
                Bubbles: true,
                Cancelable: true,
                Composed: true,
                IsTrusted: true,
                Frame: 1,
                Sequence: 1,
                Window: 0,
                Modifiers: UIActionModifiers.None,
                AuthoredId: authoredId,
                CollectionView: null,
                CollectionKey: null,
                Subject: 0
            )
        );

    private sealed class GuiWindow : EditorWindow
    {
        public GuiWindow() => Last = this;

        [ThreadStatic]
        public static GuiWindow? Last;

        public EditorGui? Gui { get; private set; }

        public List<string> Handled { get; } = new();

        protected override void CreateGui(EditorGui gui)
        {
            Gui = gui;
            gui.Load("Editor/Palette.html");
            gui.OnAction("apply", action => Handled.Add("first:" + action.EventType));
        }
    }
}
