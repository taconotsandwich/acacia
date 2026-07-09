using System;
using System.Collections.Generic;
using System.Numerics;
using Acacia.UI;

namespace Acacia.Engine;

/// <summary>
/// Runtime UI host for scripts. The retained object model lives in Acacia.UI.
/// </summary>
public static class UI
{
    private static readonly object EventGate = new();
    private static readonly List<UiEvent> CurrentEvents = new();
    private static readonly object SenderGate = new();
    private static readonly Dictionary<Type, Action<UiEvent>> EventSenders = new();

    public static UiPanel CurrentPanel
    {
        get
        {
            var script = AcaciaScript.Current;
            if (script == null)
                throw new InvalidOperationException("UI.CurrentPanel can only be used from within a script callback.");

            return UiPanel.ForCanvas(script.Entity);
        }
    }

    /// <summary>
    /// Query the UICanvas on the current script's entity for an element matching
    /// the CSS-like selector. Returns null if the canvas or element is not found.
    /// Must be called from within a script callback (Update, Start, etc.).
    /// </summary>
    public static VisualElement? Query(string selector)
    {
        // Validate the selector eagerly so bad input throws before any script-context check.
        RuntimeReferenceGuards.GetUtf8Bytes(selector, nameof(selector));
        var script = AcaciaScript.Current;
        if (script == null)
            throw new InvalidOperationException("UI.Query() can only be called from within a script callback.");

        return Query(script.Entity, selector);
    }

    public static T? Query<T>(string selector)
        where T : VisualElement
    {
        var script = AcaciaScript.Current;
        if (script == null)
            throw new InvalidOperationException("UI.Query() can only be called from within a script callback.");

        return UiPanel.ForCanvas(script.Entity).Query<T>(selector);
    }

    public static T Q<T>(string name)
        where T : VisualElement
    {
        var script = AcaciaScript.Current;
        if (script == null)
            throw new InvalidOperationException("UI.Q() can only be called from within a script callback.");

        return UiPanel.ForCanvas(script.Entity).Q<T>(name);
    }

    /// <summary>
    /// Query a specific canvas entity for an element matching the CSS-like selector.
    /// Returns null if the canvas or element is not found.
    /// </summary>
    public static VisualElement? Query(EntityRef canvas, string selector)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(selector, nameof(selector));
        EntityGuards.EnsureAlive(canvas.Inner);
        ulong handle;
        StatusCode status;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_ui_query_on(
                    canvas.Inner, (nint)ptr, bytes.Length, (nint)(&handle));
            }
        }
        if (status == StatusCode.ComponentNotFound) return null;
        ThrowIfFailed(status, "Failed to query UI element");
        return handle == 0 ? null : VisualElement.FromNativeHandle(handle);
    }

    public static T? Query<T>(EntityRef canvas, string selector)
        where T : VisualElement
    {
        return UiPanel.ForCanvas(canvas).Query<T>(selector);
    }

    /// <summary>Hit-test a canvas using canvas layout coordinates.</summary>
    public static VisualElement? HitTest(EntityRef canvas, Vector2 canvasPosition)
    {
        RuntimeReferenceGuards.RequireFinite(canvasPosition, nameof(canvasPosition));
        EntityGuards.EnsureAlive(canvas.Inner);
        ulong handle;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_ui_hit_test(
                canvas.Inner,
                canvasPosition.X,
                canvasPosition.Y,
                (nint)(&handle));
        }

        if (status == StatusCode.ComponentNotFound)
        {
            return null;
        }

        ThrowIfFailed(status, "Failed to hit-test UI element");
        return handle == 0 ? null : VisualElement.FromNativeHandle(handle);
    }

    /// <summary>Hit-test a canvas using window coordinates and the runtime UI input mapping.</summary>
    public static VisualElement? HitTestWindow(EntityRef canvas, Vector2 windowPosition)
    {
        RuntimeReferenceGuards.RequireFinite(windowPosition, nameof(windowPosition));
        EntityGuards.EnsureAlive(canvas.Inner);
        ulong handle;
        StatusCode status;
        unsafe
        {
            status = NativeMethods.acacia_ui_hit_test_window(
                canvas.Inner,
                windowPosition.X,
                windowPosition.Y,
                (nint)(&handle));
        }

        if (status == StatusCode.ComponentNotFound)
        {
            return null;
        }

        ThrowIfFailed(status, "Failed to window-hit-test UI element");
        return handle == 0 ? null : VisualElement.FromNativeHandle(handle);
    }

    public static bool IsPointerOver(EntityRef canvas, Vector2 windowPosition) =>
        HitTestWindow(canvas, windowPosition) is not null;

    public static bool IsPointerOver(EntityRef canvas) =>
        IsPointerOver(canvas, Mouse.Current.Position);

    public static bool WasPointerConsumedThisFrame()
    {
        lock (EventGate)
        {
            return CurrentEvents.Any(IsPointerInputEvent);
        }
    }

    public static int ReadEvents(Span<UiEvent> buffer)
    {
        if (buffer.Length == 0)
            return 0;

        lock (EventGate)
        {
            int count = Math.Min(buffer.Length, CurrentEvents.Count);
            for (int i = 0; i < count; i++)
                buffer[i] = CurrentEvents[i];
            return count;
        }
    }

    public static IReadOnlyList<UiEvent> ReadEvents()
    {
        lock (EventGate)
        {
            return CurrentEvents.ToArray();
        }
    }

    internal static void DispatchEventsToEventBus()
    {
        var events = DrainNativeEvents();
        lock (EventGate)
        {
            CurrentEvents.Clear();
        }

        foreach (var uiEvent in events)
            PublishManagedEvent(uiEvent);
    }

    internal static void PublishManagedEvent(UiEvent uiEvent)
    {
        ArgumentNullException.ThrowIfNull(uiEvent);
        lock (EventGate)
        {
            CurrentEvents.Add(uiEvent);
        }

        uiEvent.Target.DispatchEvent(uiEvent);
        SendConcreteEvent(uiEvent);
        if (uiEvent.Type == UiEventType.Unmounted)
        {
            VisualElement.ClearNativeState(uiEvent.Target.NativeHandle);
        }
    }

    internal static void ClearEventsForTests()
    {
        lock (EventGate)
        {
            CurrentEvents.Clear();
        }
    }

    private static IReadOnlyList<UiEvent> DrainNativeEvents()
    {
        const int ChunkSize = 64;
        var result = new List<UiEvent>();
        Span<FfiUiEvent> nativeEvents = stackalloc FfiUiEvent[ChunkSize];

        while (true)
        {
            int count;
            unsafe
            {
                fixed (FfiUiEvent* ptr = nativeEvents)
                {
                    count = NativeMethods.acacia_ui_events_read((nint)ptr, nativeEvents.Length);
                }
            }

            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read UI events", StatusCode.InvalidArgument));

            for (int i = 0; i < count; i++)
                result.Add(FromNativeEvent(nativeEvents[i]));

            if (count < ChunkSize)
                return result;
        }
    }

    private static void SendConcreteEvent(UiEvent uiEvent)
    {
        GetEventSender(uiEvent.GetType())(uiEvent);
    }

    private static Action<UiEvent> GetEventSender(Type eventType)
    {
        lock (SenderGate)
        {
            if (EventSenders.TryGetValue(eventType, out var sender))
            {
                return sender;
            }

            var method = typeof(UI)
                .GetMethod(nameof(SendTypedEvent), System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
                .MakeGenericMethod(eventType);
            sender = (Action<UiEvent>)Delegate.CreateDelegate(typeof(Action<UiEvent>), method);
            EventSenders[eventType] = sender;
            return sender;
        }
    }

    private static void SendTypedEvent<TEvent>(UiEvent uiEvent)
        where TEvent : UiEvent
    {
        Events.Send((TEvent)uiEvent);
    }

    private static bool IsPointerInputEvent(UiEvent uiEvent) =>
        uiEvent.Type is UiEventType.PointerDown
            or UiEventType.PointerUp
            or UiEventType.Click
            or UiEventType.Scroll;

    private static UiEvent FromNativeEvent(FfiUiEvent ev)
    {
        var type = (UiEventType)ev.EventType;
        EnumGuards.ThrowIfUndefined(type, nameof(ev.EventType));
        RuntimeReferenceGuards.RequireFinite(new Vector2(ev.X, ev.Y), nameof(UiEvent.Position));
        RuntimeReferenceGuards.RequireFinite(new Vector2(ev.Dx, ev.Dy), nameof(UiEvent.Delta));
        if (ev.ElementHandle == 0)
            throw new InvalidOperationException("UI event target handle must be non-zero.");

        var canvas = new EntityRef(new Entity { Bits = ev.CanvasEntity });
        var panel = UiPanel.ForCanvas(canvas);
        var target = VisualElement.FromNativeHandle(ev.ElementHandle);
        var position = new Vector2(ev.X, ev.Y);
        var delta = new Vector2(ev.Dx, ev.Dy);
        if (type == UiEventType.Click)
        {
            return new ClickEvent(panel, target, position, ev.Button);
        }

        return type is UiEventType.PointerEnter
            or UiEventType.PointerExit
            or UiEventType.PointerDown
            or UiEventType.PointerUp
            or UiEventType.Scroll
            ? new PointerEvent(type, panel, target, position, delta, ev.Button)
            : new UiEvent(type, panel, target, position, delta, ev.Button);
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
