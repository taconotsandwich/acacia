using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine.CompilerServices;

namespace Acacia.Editor;

/// <summary>
/// The <see cref="EditorEvents"/> subscriptions of one editor session. The
/// session closes it before its load context unloads, which drops every
/// handler, so none runs after a reload or keeps the old code loaded.
/// </summary>
internal sealed class ManagedEditorEventHost(
    Action<EditorEventKind>? observer = null,
    Action? onSubscriptionsChanged = null
)
{
    private static readonly JsonSerializerOptions DiagnosticJson = new()
    {
        PropertyNameCaseInsensitive = true,
        RespectRequiredConstructorParameters = true,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        Converters = { new MemberNameConverter<ConsoleLogLevel>() },
    };

    private readonly List<(EditorEventKind Kind, Delegate Handler)> _subscriptions = new();
    private bool _closed;

    internal int Count => _subscriptions.Count;

    internal uint SubscriptionMask { get; private set; }

    /// <summary>
    /// Bit position matching <c>acacia_editor_protocol::events::EditorEventKind::bit</c>.
    /// </summary>
    internal static uint KindBit(EditorEventKind kind) =>
        kind switch
        {
            EditorEventKind.PlayModeChanged => 1u << 0,
            EditorEventKind.SelectionChanged => 1u << 1,
            EditorEventKind.HierarchyChanged => 1u << 2,
            EditorEventKind.WorldChanged => 1u << 3,
            EditorEventKind.UndoChanged => 1u << 4,
            EditorEventKind.Terrain2DPointSelectionChanged => 1u << 5,
            EditorEventKind.TilemapBrushChanged => 1u << 6,
            EditorEventKind.BuildStarted => 1u << 7,
            EditorEventKind.BuildFinished => 1u << 8,
            EditorEventKind.AssetsChanged => 1u << 9,
            EditorEventKind.ConsoleEntryReceived => 1u << 10,
            EditorEventKind.ProfilerFrameReceived => 1u << 11,
            _ => 0u,
        };

    /// <summary>Drop every subscription and refuse new ones.</summary>
    public void Close()
    {
        _closed = true;
        _subscriptions.Clear();
        UpdateSubscriptionMask();
    }

    /// <summary>
    /// Run the handlers for one event the native editor sent, in the order
    /// they subscribed. A failing handler is reported and the rest still run.
    /// </summary>
    public void Raise(string eventJson)
    {
        var (kind, argument) = Decode(eventJson);
        var handlers = _subscriptions
            .Where(subscription => subscription.Kind == kind)
            .Select(subscription => subscription.Handler)
            .ToArray();
        observer?.Invoke(kind);
        foreach (var handler in handlers)
        {
            using var callback = EditorSessionContext.Running(
                $"{kind} event handler {EditorSessionContext.Name(handler)}"
            );
            try
            {
                switch (handler)
                {
                    case Action action:
                        action();
                        break;
                    case Action<PlayModeState> playMode:
                        playMode((PlayModeState)argument!);
                        break;
                    case Action<SelectionChangedEvent> selection:
                        selection((SelectionChangedEvent)argument!);
                        break;
                    case Action<WorldChangedEvent> world:
                        world((WorldChangedEvent)argument!);
                        break;
                    case Action<HierarchyChangedEvent> hierarchy:
                        hierarchy((HierarchyChangedEvent)argument!);
                        break;
                    case Action<UndoChangedEvent> undo:
                        undo((UndoChangedEvent)argument!);
                        break;
                    case Action<BuildProfile> started:
                        started((BuildProfile)argument!);
                        break;
                    case Action<BuildReport> finished:
                        finished((BuildReport)argument!);
                        break;
                    case Action<AssetChanges> assets:
                        assets((AssetChanges)argument!);
                        break;
                    case Action<ConsoleLogEntry> entry:
                        entry((ConsoleLogEntry)argument!);
                        break;
                    case Action<ProfilerFrame> frame:
                        frame((ProfilerFrame)argument!);
                        break;
                }
            }
            catch (Exception error)
            {
                EditorReports.Error(
                    $"Acacia editor event handler {EditorSessionContext.Name(handler)} for {kind} failed: {error}"
                );
            }
        }
    }

    internal void Subscribe(EditorEventKind kind, Delegate handler)
    {
        RequireHandler(kind, handler);
        if (_closed)
        {
            throw new InvalidOperationException(
                "The editor code that subscribed to EditorEvents has unloaded. Subscribe from an [OnCodeInitializing] "
                    + "hook."
            );
        }

        _subscriptions.Add((kind, handler));
        UpdateSubscriptionMask();
    }

    /// <summary>Remove the latest equal subscription, as a multicast delegate does.</summary>
    internal void Unsubscribe(EditorEventKind kind, Delegate handler)
    {
        RequireHandler(kind, handler);
        var index = _subscriptions.FindLastIndex(subscription =>
            subscription.Kind == kind && subscription.Handler.Equals(handler)
        );
        if (index >= 0)
        {
            _subscriptions.RemoveAt(index);
            UpdateSubscriptionMask();
        }
    }

    private void UpdateSubscriptionMask()
    {
        uint mask = 0u;
        foreach (var (kind, _) in _subscriptions)
        {
            mask |= KindBit(kind);
        }

        if (mask == SubscriptionMask)
        {
            return;
        }

        SubscriptionMask = mask;
        onSubscriptionsChanged?.Invoke();
    }

    private static void RequireHandler(EditorEventKind kind, Delegate handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        var expected = kind switch
        {
            EditorEventKind.PlayModeChanged => typeof(Action<PlayModeState>),
            EditorEventKind.SelectionChanged => typeof(Action<SelectionChangedEvent>),
            EditorEventKind.WorldChanged => typeof(Action<WorldChangedEvent>),
            EditorEventKind.UndoChanged => typeof(Action<UndoChangedEvent>),
            EditorEventKind.BuildStarted => typeof(Action<BuildProfile>),
            EditorEventKind.BuildFinished => typeof(Action<BuildReport>),
            EditorEventKind.AssetsChanged => typeof(Action<AssetChanges>),
            EditorEventKind.HierarchyChanged => typeof(Action<HierarchyChangedEvent>),
            EditorEventKind.Terrain2DPointSelectionChanged => typeof(Action),
            EditorEventKind.TilemapBrushChanged => typeof(Action),
            EditorEventKind.ConsoleEntryReceived => typeof(Action<ConsoleLogEntry>),
            EditorEventKind.ProfilerFrameReceived => typeof(Action<ProfilerFrame>),
            _ => throw new ArgumentException($"Unknown editor event kind {kind}."),
        };
        if (handler.GetType() != expected)
        {
            throw new ArgumentException($"A {kind} handler must be {expected.Name}, not {handler.GetType().Name}.");
        }
    }

    private static (EditorEventKind Kind, object? Argument) Decode(string eventJson)
    {
        using var document = JsonDocument.Parse(eventJson);
        var root = document.RootElement;
        var kind = root.GetProperty("kind").GetString();
        return kind switch
        {
            "playModeChanged" => (
                EditorEventKind.PlayModeChanged,
                DataValueReader.ParseEnum<PlayModeState>(root.GetProperty("state").GetString() ?? string.Empty, "state")
            ),
            "selectionChanged" => (
                EditorEventKind.SelectionChanged,
                new SelectionChangedEvent(Nodes(root.GetProperty("previous")), Nodes(root.GetProperty("current")))
            ),
            "worldChanged" => (
                EditorEventKind.WorldChanged,
                new WorldChangedEvent(
                    root.GetProperty("previousPath").GetString(),
                    root.GetProperty("currentPath").GetString()
                )
            ),
            "hierarchyChanged" => (
                EditorEventKind.HierarchyChanged,
                new HierarchyChangedEvent(
                    Nodes(root.GetProperty("added")),
                    Nodes(root.GetProperty("removed")),
                    Nodes(root.GetProperty("modified"))
                )
            ),
            "undoChanged" => (
                EditorEventKind.UndoChanged,
                new UndoChangedEvent(
                    root.GetProperty("canUndo").GetBoolean(),
                    root.GetProperty("canRedo").GetBoolean(),
                    root.GetProperty("nextUndoLabel").GetString(),
                    root.GetProperty("nextRedoLabel").GetString()
                )
            ),
            "terrain2dPointSelectionChanged" => (EditorEventKind.Terrain2DPointSelectionChanged, null),
            "tilemapBrushChanged" => (EditorEventKind.TilemapBrushChanged, null),
            "buildStarted" => (EditorEventKind.BuildStarted, PlayerBuildJson.Profile(root.GetProperty("build"))),
            "buildFinished" => (EditorEventKind.BuildFinished, PlayerBuildJson.Report(root.GetProperty("report"))),
            "assetsChanged" => (EditorEventKind.AssetsChanged, AssetChangesJson.Changes(root.GetProperty("changes"))),
            "consoleEntryReceived" => (
                EditorEventKind.ConsoleEntryReceived,
                Diagnostic<ConsoleLogEntry>(root.GetProperty("entry"))
            ),
            "profilerFrameReceived" => (
                EditorEventKind.ProfilerFrameReceived,
                Diagnostic<ProfilerFrame>(root.GetProperty("frame"))
            ),
            _ => throw new ArgumentException($"Unknown editor event '{kind}'."),
        };
    }

    private static T Diagnostic<T>(JsonElement value)
        where T : class =>
        value.Deserialize<T>(DiagnosticJson)
        ?? throw new ArgumentException($"An editor event requires a {typeof(T).Name} payload.");

    private static IReadOnlyList<NodeRef> Nodes(JsonElement array) =>
        array.EnumerateArray().Select(node => new NodeRef(node.GetString() ?? string.Empty)).ToArray();

    /// <summary>
    /// Reads an enum in a diagnostic payload by the serializer rule: a declared member
    /// name or its snake_case form, never a number or a comma-joined list.
    /// </summary>
    private sealed class MemberNameConverter<TEnum> : JsonConverter<TEnum>
        where TEnum : struct, Enum
    {
        public override TEnum Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
            reader.TokenType == JsonTokenType.String
            && DataValueReader.TryParseEnum(reader.GetString()!, out TEnum value)
                ? value
                : throw new JsonException($"A {typeof(TEnum).Name} must be a member name.");

        public override void Write(Utf8JsonWriter writer, TEnum value, JsonSerializerOptions options) =>
            writer.WriteStringValue(DataValueReader.EnumName(value));
    }
}
