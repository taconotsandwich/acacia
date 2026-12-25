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
        var host = new NativeEditorHost(transport);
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
        var host = new NativeEditorHost(transport);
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
        var host = new NativeEditorHost(new RecordingTransport());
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
        var gui = new EditorGui(() => { });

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
        var host = new NativeEditorHost(new RecordingTransport());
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
        var gui = new EditorGui(() => { });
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
        Assert.Empty(elementType.GetProperties().Where(property => property.CanWrite && !property.CanRead));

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
                "SetImage",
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
