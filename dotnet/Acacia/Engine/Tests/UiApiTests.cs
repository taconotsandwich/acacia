using System.Numerics;
using System.Reflection;
using Acacia.UI;
using Acacia.UI.Controls;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class UiClickHandler : AcaciaScript, IHandle<ClickEvent>
{
    public int Count { get; private set; }

    public VisualElement? LastTarget { get; private set; }

    public void Handle(ClickEvent e)
    {
        Count++;
        LastTarget = e.Target;
    }
}

public sealed class UiBaseEventHandler : AcaciaScript, IHandle<UiEvent>
{
    public int Count { get; private set; }

    public UiEvent? LastEvent { get; private set; }

    public void Handle(UiEvent e)
    {
        Count++;
        LastEvent = e;
    }
}

public sealed class UiApiTests
{
    public UiApiTests()
    {
        Events.ClearForTests();
        EventBus<ClickEvent>.Clear();
        UI.ClearEventsForTests();
    }

    [Fact]
    public void PublicUiApiSurface_IsFrozen()
    {
        var assembly = typeof(VisualElement).Assembly;
        var publicTypes = assembly.GetTypes()
            .Where(type => type.IsPublic
                && (type.Namespace == "Acacia.UI" || type.Namespace == "Acacia.UI.Controls"))
            .Select(type => type.IsGenericTypeDefinition
                ? $"{type.Namespace}.{type.Name}"
                : type.FullName!)
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(
            new[]
            {
                "Acacia.UI.ChangeEvent`1",
                "Acacia.UI.ClassList",
                "Acacia.UI.ClickEvent",
                "Acacia.UI.Controls.Button",
                "Acacia.UI.Controls.IItemsSource",
                "Acacia.UI.Controls.ITreeDataSource",
                "Acacia.UI.Controls.Label",
                "Acacia.UI.Controls.ListView",
                "Acacia.UI.Controls.ListView`1",
                "Acacia.UI.Controls.Panel",
                "Acacia.UI.Controls.PlaybackState",
                "Acacia.UI.Controls.Slider",
                "Acacia.UI.Controls.TextField",
                "Acacia.UI.Controls.Toggle",
                "Acacia.UI.Controls.TreeView",
                "Acacia.UI.Controls.TreeView`1",
                "Acacia.UI.Controls.Video",
                "Acacia.UI.KeyEvent",
                "Acacia.UI.PointerEvent",
                "Acacia.UI.Style",
                "Acacia.UI.StyleRule",
                "Acacia.UI.StyleSheet",
                "Acacia.UI.UIPickingMode",
                "Acacia.UI.UiDocument",
                "Acacia.UI.UiEvent",
                "Acacia.UI.UiEventType",
                "Acacia.UI.UiPanel",
                "Acacia.UI.UiPropagationPhase",
                "Acacia.UI.VisualElement",
            },
            publicTypes);

        AssertMembers<VisualElement>(
            properties: new[]
            {
                "Children",
                "Classes",
                "Enabled",
                "Focusable",
                "IsActive",
                "IsAlive",
                "IsAttached",
                "IsFocused",
                "IsHovered",
                "IsNativeBacked",
                "Name",
                "Panel",
                "Parent",
                "PickingMode",
                "Style",
                "Text",
                "Visible",
            },
            methods: new[]
            {
                "Add",
                "CapturePointer",
                "Clear",
                "Focus",
                "GetAttribute",
                "Off",
                "On",
                "Q",
                "Query",
                "QueryAll",
                "ReleasePointer",
                "Remove",
                "RemoveAttribute",
                "SetAttribute",
            },
            events: Array.Empty<string>());

        AssertMembers<UiPanel>(
            properties: new[] { "Document", "FocusedElement", "Root", "StyleSheets" },
            methods: new[] { "AddStyleSheet", "ApplyStyles", "ClearStyleSheets", "GetPointerCapture", "HitTest", "HitTestWindow", "IsPointerOver", "Q", "Query", "QueryAll", "SetStyleSheet" },
            events: Array.Empty<string>());

        AssertMembers<UiDocument>(
            properties: new[] { "Root", "SourcePath", "StyleSheetPaths", "StyleSheets", "SupportedExtensions" },
            methods: new[] { "Load", "Parse", "Save", "ToMarkup" },
            events: Array.Empty<string>());

        AssertMembers<StyleSheet>(
            properties: new[] { "Content", "Rules", "SupportedExtensions" },
            methods: new[] { "Load", "Parse", "Save" },
            events: Array.Empty<string>());

        AssertMembers<Button>(
            properties: new[]
            {
                "Children",
                "Classes",
                "Enabled",
                "Focusable",
                "IsActive",
                "IsAlive",
                "IsAttached",
                "IsFocused",
                "IsHovered",
                "IsNativeBacked",
                "Name",
                "Panel",
                "Parent",
                "PickingMode",
                "Style",
                "Text",
                "Visible",
            },
            methods: new[]
            {
                "Add",
                "CapturePointer",
                "Clear",
                "Focus",
                "GetAttribute",
                "Off",
                "On",
                "Q",
                "Query",
                "QueryAll",
                "ReleasePointer",
                "Remove",
                "RemoveAttribute",
                "SetAttribute",
            },
            events: new[] { "Clicked" });
    }

    [Fact]
    public void LegacyRuntimeUiApiSurface_IsRemoved()
    {
        var assembly = typeof(VisualElement).Assembly;

        Assert.Null(assembly.GetType("Acacia.Engine.Element", throwOnError: false));
        Assert.Null(assembly.GetType("Acacia.Engine.ElementStyle", throwOnError: false));
        Assert.Null(assembly.GetType("Acacia.Engine.UIEvent", throwOnError: false));
        Assert.NotNull(assembly.GetType("Acacia.UI.VisualElement", throwOnError: false));
        Assert.NotNull(assembly.GetType("Acacia.UI.UiEvent", throwOnError: false));
    }

    [Fact]
    public void NativeUiDocumentSyncBinding_IsPresentAndTyped()
    {
        var method = typeof(NativeMethods).GetMethod(
            "acacia_ui_canvas_set_markup",
            BindingFlags.NonPublic | BindingFlags.Static);

        Assert.NotNull(method);
        Assert.Equal(typeof(StatusCode), method.ReturnType);
        Assert.Equal(
            new[] { typeof(Entity), typeof(IntPtr), typeof(int) },
            method.GetParameters().Select(parameter => parameter.ParameterType).ToArray());

        var hitTest = typeof(NativeMethods).GetMethod(
            "acacia_ui_hit_test",
            BindingFlags.NonPublic | BindingFlags.Static);
        Assert.NotNull(hitTest);
        Assert.Equal(typeof(StatusCode), hitTest.ReturnType);
        Assert.Equal(
            new[] { typeof(Entity), typeof(float), typeof(float), typeof(IntPtr) },
            hitTest.GetParameters().Select(parameter => parameter.ParameterType).ToArray());

        var hitTestWindow = typeof(NativeMethods).GetMethod(
            "acacia_ui_hit_test_window",
            BindingFlags.NonPublic | BindingFlags.Static);
        Assert.NotNull(hitTestWindow);
        Assert.Equal(typeof(StatusCode), hitTestWindow.ReturnType);
        Assert.Equal(
            new[] { typeof(Entity), typeof(float), typeof(float), typeof(IntPtr) },
            hitTestWindow.GetParameters().Select(parameter => parameter.ParameterType).ToArray());
    }

    [Fact]
    public void PickingMode_MapsToPointerEventsStyle()
    {
        var element = new VisualElement();

        Assert.Equal(UIPickingMode.Position, element.PickingMode);
        element.PickingMode = UIPickingMode.Ignore;
        Assert.Equal("none", element.Style.PointerEvents);
        Assert.Equal(UIPickingMode.Ignore, element.PickingMode);
        element.PickingMode = UIPickingMode.Position;
        Assert.Null(element.Style.PointerEvents);
    }

    [Fact]
    public void NativeTextOutput_NullPointerMeansEmptyText()
    {
        Assert.Equal(string.Empty, VisualElement.DecodeNativeTextOutput(0, 0));
        Assert.Equal(string.Empty, VisualElement.DecodeNativeTextOutput(0, 12));
    }

    [Fact]
    public void NativeOptionalStringOutput_NullPointerMeansMissingValue()
    {
        Assert.Null(VisualElement.DecodeNativeOptionalStringOutput(0, 0));
        Assert.Null(VisualElement.DecodeNativeOptionalStringOutput(0, 12));
    }

    [Fact]
    public void PublishManagedEvent_DispatchesElementCallbacksAndBubbles()
    {
        var root = new Panel();
        var button = new Button { Name = "save" };
        root.Add(button);

        var targetCount = 0;
        var rootPhases = new List<UiPropagationPhase>();

        button.On<ClickEvent>(e =>
        {
            targetCount++;
            Assert.Equal(UiPropagationPhase.Target, e.Phase);
            Assert.Same(button, e.CurrentTarget);
        });
        root.On<UiEvent>(e =>
        {
            rootPhases.Add(e.Phase);
            Assert.Same(root, e.CurrentTarget);
        });

        UI.PublishManagedEvent(new ClickEvent(panel: null, button, Vector2.Zero, button: 0));

        Assert.Equal(1, targetCount);
        Assert.Equal(new[] { UiPropagationPhase.TrickleDown, UiPropagationPhase.BubbleUp }, rootPhases);
    }

    [Fact]
    public void EventPropagation_CanPreventDefaultAndStopPropagation()
    {
        var root = new Panel();
        var button = new Button();
        root.Add(button);
        var targetDefaultPrevented = false;
        var bubbleCount = 0;

        root.On<UiEvent>(e =>
        {
            if (e.Phase == UiPropagationPhase.TrickleDown)
            {
                e.PreventDefault();
            }
            else if (e.Phase == UiPropagationPhase.BubbleUp)
            {
                bubbleCount++;
            }
        });
        button.On<ClickEvent>(e =>
        {
            targetDefaultPrevented = e.IsDefaultPrevented;
            e.StopPropagation();
        });

        UI.PublishManagedEvent(new ClickEvent(panel: null, button, Vector2.Zero, button: 0));

        Assert.True(targetDefaultPrevented);
        Assert.Equal(0, bubbleCount);
    }

    [Fact]
    public void UiPanel_AttachesAndDetachesDocumentTree()
    {
        var root = new Panel();
        var button = new Button { Name = "save" };
        root.Add(button);
        var document = new UiDocument(root);
        var rootMounted = 0;
        var rootUnmounted = 0;
        var childUnmounted = 0;

        root.On<UiEvent>(e =>
        {
            if (e.CurrentTarget == root && e.Phase == UiPropagationPhase.Target && e.Type == UiEventType.Mounted)
            {
                rootMounted++;
            }
            else if (e.CurrentTarget == root && e.Phase == UiPropagationPhase.Target && e.Type == UiEventType.Unmounted)
            {
                rootUnmounted++;
            }
        });
        button.On<UiEvent>(e =>
        {
            if (e.CurrentTarget == button && e.Phase == UiPropagationPhase.Target && e.Type == UiEventType.Unmounted)
            {
                childUnmounted++;
            }
        });

        var panel = new UiPanel { Document = document };

        Assert.True(root.IsAttached);
        Assert.True(button.IsAttached);
        Assert.Same(panel, root.Panel);
        Assert.Same(panel, button.Panel);
        Assert.Equal(1, rootMounted);

        root.Remove(button);

        Assert.False(button.IsAttached);
        Assert.Null(button.Panel);
        Assert.Equal(1, childUnmounted);

        panel.Document = new UiDocument(new Panel());

        Assert.False(root.IsAttached);
        Assert.Null(root.Panel);
        Assert.Equal(1, rootUnmounted);
    }

    [Fact]
    public void VisualElementAdd_RejectsCycles()
    {
        var root = new Panel();
        var child = new Panel();
        root.Add(child);

        Assert.Throws<InvalidOperationException>(() => root.Add(root));
        Assert.Throws<InvalidOperationException>(() => child.Add(root));
        Assert.Same(root, child.Parent);
        Assert.Single(root.Children);
    }

    [Fact]
    public void Detach_ToleratesUnmountCallbacksThatMutateChildren()
    {
        var root = new Panel();
        var first = new Button { Name = "first" };
        var second = new Button { Name = "second" };
        root.Add(first);
        root.Add(second);
        var panel = new UiPanel { Document = new UiDocument(root) };

        first.On<UiEvent>(e =>
        {
            if (e.Type == UiEventType.Unmounted && e.Phase == UiPropagationPhase.Target)
            {
                root.Remove(second);
            }
        });

        panel.Document = new UiDocument(new Panel());

        Assert.False(first.IsAttached);
        Assert.False(second.IsAttached);
        Assert.Null(first.Panel);
        Assert.Null(second.Panel);
    }

    [Fact]
    public void FocusAndPointerCapture_ArePanelScopedAndClearedOnDetach()
    {
        var root = new Panel();
        var button = new Button();
        root.Add(button);
        var panel = new UiPanel { Document = new UiDocument(root) };

        button.Focus();
        button.CapturePointer(7);

        Assert.Same(button, panel.FocusedElement);
        Assert.Same(button, panel.GetPointerCapture(7));

        root.Remove(button);

        Assert.Null(panel.FocusedElement);
        Assert.Null(panel.GetPointerCapture(7));
    }

    [Fact]
    public void NativeHandleWrappers_ShareCallbackState()
    {
        const ulong Handle = 0x0000000100000002UL;
        var registered = VisualElement.FromNativeHandle<Button>(Handle);
        var target = VisualElement.FromNativeHandle(Handle);
        var count = 0;

        registered.On<ClickEvent>(_ => count++);

        UI.PublishManagedEvent(new ClickEvent(panel: null, target, Vector2.Zero, button: 0));

        Assert.Equal(1, count);
    }

    [Fact]
    public void UnmountedEvent_ClearsNativeHandleCallbackState()
    {
        const ulong Handle = 0x0000000100000003UL;
        var registered = VisualElement.FromNativeHandle<Button>(Handle);
        var unmountedTarget = VisualElement.FromNativeHandle(Handle);
        var count = 0;

        registered.On<ClickEvent>(_ => count++);
        UI.PublishManagedEvent(new UiEvent(
            UiEventType.Unmounted,
            panel: null,
            unmountedTarget,
            Vector2.Zero,
            Vector2.Zero,
            button: 0));

        var newTarget = VisualElement.FromNativeHandle(Handle);
        UI.PublishManagedEvent(new ClickEvent(panel: null, newTarget, Vector2.Zero, button: 0));

        Assert.Equal(0, count);
    }

    [Fact]
    public void ButtonClicked_UnsubscribesFromRetainedCallback()
    {
        var button = new Button();
        var count = 0;
        void Handler() => count++;

        button.Clicked += Handler;
        button.Clicked -= Handler;
        UI.PublishManagedEvent(new ClickEvent(panel: null, button, Vector2.Zero, button: 0));

        Assert.Equal(0, count);

        button.Clicked += Handler;
        UI.PublishManagedEvent(new ClickEvent(panel: null, button, Vector2.Zero, button: 0));

        Assert.Equal(1, count);
    }

    [Fact]
    public void PublishManagedEvent_RoutesConcreteEventToEventBus()
    {
        var handler = new UiClickHandler();
        var baseHandler = new UiBaseEventHandler();
        var button = new Button();

        UI.PublishManagedEvent(new ClickEvent(panel: null, button, Vector2.Zero, button: 0));
        Events.Swap();

        Assert.Equal(1, handler.Count);
        Assert.Same(button, handler.LastTarget);
        Assert.Equal(1, baseHandler.Count);
        Assert.IsType<ClickEvent>(baseHandler.LastEvent);
        Assert.Equal(1, Events.Read<ClickEvent>().Count);
    }

    [Fact]
    public void ReadEvents_ReturnsLastPublishedUiEvents()
    {
        var button = new Button();
        var uiEvent = new ClickEvent(panel: null, button, Vector2.Zero, button: 0);

        UI.PublishManagedEvent(uiEvent);

        var events = UI.ReadEvents();
        Assert.Single(events);
        Assert.Same(uiEvent, events[0]);
    }

    [Fact]
    public void UiDocumentParse_BuildsRetainedControlTree()
    {
        var document = UiDocument.Parse(
            "<Panel name=\"root\"><Button name=\"save\" class=\"primary danger\" text=\"Save\" style=\"display: flex; width: 120px\" /></Panel>");

        var button = document.Root.Q<Button>("save");

        Assert.NotNull(button);
        Assert.Equal("Save", button.Text);
        Assert.True(button.Classes.Contains("primary"));
        Assert.True(button.Classes.Contains("danger"));
        Assert.Equal("primary danger", button.GetAttribute("class"));
        Assert.Equal("flex", button.Style.Display);
        Assert.Equal("120px", button.Style.Width);
    }

    [Fact]
    public void VideoControl_ParsesAttributesAndDrivesPlayback()
    {
        var document = UiDocument.Parse(
            "<Panel name=\"root\"><Video name=\"screen\" src=\"intro.gif\" loop=\"true\" autoplay=\"true\" playback-speed=\"0.5\" /></Panel>");

        var video = document.Root.Q<Video>("screen");

        Assert.NotNull(video);
        Assert.Equal("intro.gif", video!.Src);
        Assert.True(video.Loop);
        Assert.True(video.Autoplay);
        Assert.Equal(0.5f, video.PlaybackSpeed);

        video.Play();
        Assert.Equal("true", video.GetAttribute("data-playing"));
        video.Pause();
        Assert.Equal("false", video.GetAttribute("data-playing"));
        video.Stop();
        Assert.Equal("stopped", video.GetAttribute("data-playing"));

        // The element serializes back to a <Video> tag for native canvas sync.
        var markup = new UiDocument(video).ToMarkup(Array.Empty<StyleSheet>());
        Assert.Contains("Video", markup);
    }

    [Fact]
    public void VideoControl_SeekAndStatusGetters()
    {
        var video = new Video();

        video.Seek(1.5f);
        Assert.Equal("1.5", video.GetAttribute("data-seek"));

        // Defaults when the engine has not written status attributes yet.
        Assert.Equal(0f, video.Position);
        Assert.Equal(0f, video.Duration);
        Assert.Equal(0f, video.Progress);
        Assert.Equal(PlaybackState.Stopped, video.State);

        // The engine publishes status as data-* attributes each frame.
        video.SetAttribute("data-position", "0.5");
        video.SetAttribute("data-duration", "2");
        video.SetAttribute("data-state", "paused");

        Assert.Equal(0.5f, video.Position);
        Assert.Equal(2f, video.Duration);
        Assert.Equal(0.25f, video.Progress);
        Assert.Equal(PlaybackState.Paused, video.State);
    }

    [Fact]
    public void UiDocumentParse_HtmlRootExtractsStyleSheetsAndLinks()
    {
        var document = UiDocument.Parse(
            """
            <html>
              <head>
                <style>:root { --accent: #f00; } Button.primary { color: var(--accent); }</style>
                <link rel="stylesheet" href="theme.css" />
              </head>
              <body><Panel name="root"><Button name="save" class="primary" /></Panel></body>
            </html>
            """);

        Assert.IsType<Panel>(document.Root);
        Assert.Single(document.StyleSheets);
        Assert.Single(document.StyleSheetPaths);
        Assert.Equal("theme.css", document.StyleSheetPaths[0]);
        Assert.NotEmpty(document.StyleSheets[0].Rules);
    }

    [Fact]
    public void UiDocumentToMarkup_SerializesTreeAndStyleSheetsForNativeSync()
    {
        var document = new UiDocument(new Panel { Name = "root" });
        var button = new Button { Name = "save", Text = "Save" };
        button.Classes.Add("primary");
        button.Style.Width = "120px";
        document.Root.Add(button);

        var markup = document.ToMarkup(new[] { StyleSheet.Parse("Button.primary { color: #f00; }") });

        Assert.Contains("<html>", markup);
        Assert.Contains("<style><![CDATA[Button.primary { color: #f00; }]]></style>", markup);
        Assert.Contains("name=\"save\"", markup);
        Assert.Contains("class=\"primary\"", markup);
        Assert.Contains("style=\"width: 120px;\"", markup);
        Assert.Contains(">Save</Button>", markup);
    }

    [Fact]
    public void UiDocumentLoadSave_ResolvesRelativeStyleSheets()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"acacia-ui-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            File.WriteAllText(Path.Combine(directory, "theme.css"), "Button { color: #f00; }");
            var documentPath = Path.Combine(directory, "view.html");
            File.WriteAllText(
                documentPath,
                """
                <html>
                  <head><link rel="stylesheet" href="theme.css" /></head>
                  <body><Panel><Button name="save" /></Panel></body>
                </html>
                """);

            var document = UiDocument.Load(documentPath);
            var savedPath = Path.Combine(directory, "saved.html");

            Assert.Equal(documentPath, document.SourcePath);
            Assert.Single(document.StyleSheets);
            Assert.Equal("theme.css", Assert.Single(document.StyleSheetPaths));
            Assert.Equal("#f00", new UiPanel { Document = document }.Q<Button>("save").Style.Color);
            document.Save(savedPath);
            Assert.Equal(savedPath, document.SourcePath);
            Assert.True(File.Exists(savedPath));
            Assert.Contains("<link rel=\"stylesheet\" href=\"theme.css\" />", File.ReadAllText(savedPath));
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void UiDocumentParse_InvalidMarkupReportsLocation()
    {
        var exception = Assert.Throws<InvalidDataException>(
            () => UiDocument.Parse("<html><body><Panel></body></html>"));

        Assert.Contains("Invalid UI document markup", exception.Message);
        Assert.Contains("line", exception.Message);
        Assert.Contains("position", exception.Message);
    }

    [Fact]
    public void UiDocumentParse_RejectsUnsupportedElementTags()
    {
        var exception = Assert.Throws<InvalidDataException>(
            () => UiDocument.Parse("<Panel><unknown-widget /></Panel>"));

        Assert.Contains("Unsupported UI element tag 'unknown-widget'", exception.Message);
    }

    [Fact]
    public void UiDocumentLoad_MissingRelativeStyleSheetReportsResolvedPath()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"acacia-ui-missing-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            var documentPath = Path.Combine(directory, "view.html");
            File.WriteAllText(
                documentPath,
                """
                <html>
                  <head><link rel="stylesheet" href="missing.css" /></head>
                  <body><Panel /></body>
                </html>
                """);

            var exception = Assert.Throws<FileNotFoundException>(() => UiDocument.Load(documentPath));

            Assert.Contains(Path.Combine(directory, "missing.css"), exception.Message);
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void StyleSheetLoad_RejectsNonCssExtension()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"acacia-ui-style-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            var path = Path.Combine(directory, "theme.style");
            File.WriteAllText(path, "Button { color: #f00; }");

            var exception = Assert.Throws<InvalidDataException>(() => StyleSheet.Load(path));

            Assert.Contains(".css", exception.Message);
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void StyleSheetParse_InvalidDeclarationReportsProblem()
    {
        var exception = Assert.Throws<InvalidDataException>(
            () => StyleSheet.Parse("Button { color }"));

        Assert.Contains("Invalid style declaration", exception.Message);
        Assert.Contains("property: value", exception.Message);
    }

    [Fact]
    public void UiPanelApplyStyles_CascadesWithVariablesSpecificityAndInlineOverride()
    {
        var document = UiDocument.Parse(
            """
            <html>
              <head><style>
                :root { --accent: #f00; }
                Panel Button { background-color: #111; }
                Button.primary { color: var(--accent); width: 100px; height: 10px; }
                #save { width: 120px; }
              </style></head>
              <body><Panel>
                <Button name="save" class="primary" style="height: 30px" />
              </Panel></body>
            </html>
            """);
        var panel = new UiPanel { Document = document };
        var button = panel.Q<Button>("save");

        Assert.Equal("#f00", button.Style.Color);
        Assert.Equal("#111", button.Style.BackgroundColor);
        Assert.Equal("120px", button.Style.Width);
        Assert.Equal("30px", button.Style.Height);

        panel.AddStyleSheet(StyleSheet.Parse("Button.primary { color: #0f0; }"));

        Assert.Equal("#0f0", button.Style.Color);
        Assert.Equal("120px", button.Style.Width);
        Assert.Equal("30px", button.Style.Height);
    }

    [Fact]
    public void UiPanelApplyStyles_ResolvesVariablesDeclaredOnSameElement()
    {
        var document = UiDocument.Parse(
            """
            <html>
              <head><style>
                Button { --accent: #123456; color: var(--accent); }
              </style></head>
              <body><Panel><Button name="save" /></Panel></body>
            </html>
            """);
        var panel = new UiPanel { Document = document };

        Assert.Equal("#123456", panel.Q<Button>("save").Style.Color);
    }

    [Fact]
    public void UiPanelQueryAll_ReturnsEveryLocalMatch()
    {
        var panel = new UiPanel
        {
            Document = UiDocument.Parse(
                "<Panel><Button name=\"save\" class=\"action\" /><Button name=\"cancel\" class=\"action\" /></Panel>"),
        };

        var actions = panel.QueryAll<Button>(".action");

        Assert.Equal(2, actions.Count);
        Assert.Equal("save", actions[0].Name);
        Assert.Equal("cancel", actions[1].Name);
    }

    [Fact]
    public void Controls_ExposeTypedValueChangeSemantics()
    {
        var text = new TextField();
        ChangeEvent<string>? textChange = null;
        text.ValueChanged += change => textChange = change;

        text.Value = "hello";
        text.Value = "hello";

        Assert.Equal("hello", text.Text);
        Assert.NotNull(textChange);
        Assert.Equal(string.Empty, textChange.PreviousValue);
        Assert.Equal("hello", textChange.NewValue);

        var toggle = new Toggle();
        ChangeEvent<bool>? toggleChange = null;
        toggle.ValueChanged += change => toggleChange = change;

        toggle.Value = true;

        Assert.True(toggle.Value);
        Assert.Equal("true", toggle.GetAttribute("checked"));
        Assert.NotNull(toggleChange);
        Assert.False(toggleChange.PreviousValue);
        Assert.True(toggleChange.NewValue);

        var slider = new Slider { Min = 2.0f, Max = 4.0f };
        ChangeEvent<float>? sliderChange = null;
        slider.ValueChanged += change => sliderChange = change;

        slider.Value = 10.0f;

        Assert.Equal(4.0f, slider.Value);
        Assert.Equal("2", slider.GetAttribute("min"));
        Assert.Equal("4", slider.GetAttribute("max"));
        Assert.Equal("4", slider.GetAttribute("value"));
        Assert.NotNull(sliderChange);
        Assert.Equal(2.0f, sliderChange.PreviousValue);
        Assert.Equal(4.0f, sliderChange.NewValue);
    }

    private static void AssertMembers<T>(
        IReadOnlyList<string> properties,
        IReadOnlyList<string> methods,
        IReadOnlyList<string> events)
    {
        var type = typeof(T);
        Assert.Equal(
            properties,
            type.GetProperties(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
                .Where(property => property.DeclaringType == type || type == typeof(Button))
                .Where(property => property.DeclaringType != typeof(object))
                .Select(property => property.Name)
                .Distinct()
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
        Assert.Equal(
            methods,
            type.GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
                .Where(method => !method.IsSpecialName)
                .Where(method => method.DeclaringType == type || type == typeof(Button))
                .Where(method => method.DeclaringType != typeof(object))
                .Select(method => method.Name)
                .Distinct()
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
        Assert.Equal(
            events,
            type.GetEvents(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
                .Where(eventInfo => eventInfo.DeclaringType == type || type == typeof(Button))
                .Select(eventInfo => eventInfo.Name)
                .Distinct()
                .OrderBy(name => name, StringComparer.Ordinal)
                .ToArray());
    }
}
