using System;
using System.Collections.Generic;
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Static entry point for querying UI elements from scripts.
/// </summary>
public static class UI
{
    private static readonly Queue<UIEvent> s_pendingEvents = new();

    /// <summary>
    /// Query the UICanvas on the current script's entity for an element matching
    /// the CSS-like selector. Returns null if the canvas or element is not found.
    /// Must be called from within a script callback (Update, Start, etc.).
    /// </summary>
    public static Element? Query(string selector)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(selector, nameof(selector));
        var script = AcaciaScript.Current;
        if (script == null)
            throw new InvalidOperationException("UI.Query() can only be called from within a script callback.");

        ulong handle;
        StatusCode status;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_ui_query(
                    script.Entity.Inner, (nint)ptr, bytes.Length, (nint)(&handle));
            }
        }
        if (status == StatusCode.ComponentNotFound) return null;
        ThrowIfFailed(status, "Failed to query UI element");
        return handle == 0 ? null : new Element(handle);
    }

    /// <summary>
    /// Query a specific canvas entity for an element matching the CSS-like selector.
    /// Returns null if the canvas or element is not found.
    /// </summary>
    public static Element? Query(EntityRef canvas, string selector)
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
        return handle == 0 ? null : new Element(handle);
    }

    public static int ReadEvents(Span<UIEvent> buffer)
    {
        if (buffer.Length == 0)
            return 0;

        int count = 0;
        while (count < buffer.Length && s_pendingEvents.Count > 0)
        {
            buffer[count] = s_pendingEvents.Dequeue();
            count++;
        }

        if (count == buffer.Length)
            return count;

        count += ReadNativeEvents(buffer[count..]);
        return count;
    }

    private static int ReadNativeEvents(Span<UIEvent> buffer)
    {
        if (buffer.Length == 0)
            return 0;

        Span<FfiUiEvent> nativeEvents = buffer.Length <= 128
            ? stackalloc FfiUiEvent[buffer.Length]
            : new FfiUiEvent[buffer.Length];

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
            buffer[i] = FromNativeEvent(nativeEvents[i]);

        return count;
    }

    public static IReadOnlyList<UIEvent> ReadEvents()
    {
        const int ChunkSize = 64;
        var result = new List<UIEvent>();
        UIEvent[] buffer = new UIEvent[ChunkSize];

        while (true)
        {
            int count = ReadEvents(buffer);
            for (int i = 0; i < count; i++)
                result.Add(buffer[i]);

            if (count < ChunkSize)
                return result;
        }
    }

    internal static void DispatchEventsToEventBus()
    {
        const int ChunkSize = 64;
        UIEvent[] buffer = new UIEvent[ChunkSize];

        while (true)
        {
            int count = ReadNativeEvents(buffer);
            for (int i = 0; i < count; i++)
            {
                Events.Send(buffer[i]);
                s_pendingEvents.Enqueue(buffer[i]);
            }

            if (count < ChunkSize)
                return;
        }
    }

    private static UIEvent FromNativeEvent(FfiUiEvent ev)
    {
        var eventType = (UIEventType)ev.EventType;
        EnumGuards.ThrowIfUndefined(eventType, nameof(ev.EventType));
        RuntimeReferenceGuards.RequireFinite(new Vector2(ev.X, ev.Y), nameof(UIEvent.Position));
        RuntimeReferenceGuards.RequireFinite(new Vector2(ev.Dx, ev.Dy), nameof(UIEvent.Delta));
        if (ev.ElementHandle == 0)
            throw new InvalidOperationException("UI event target handle must be non-zero.");

        var canvas = new EntityRef(new Entity { Bits = ev.CanvasEntity });
        var target = new Element(ev.ElementHandle);
        return new UIEvent(
            eventType,
            canvas,
            target,
            new Vector2(ev.X, ev.Y),
            new Vector2(ev.Dx, ev.Dy),
            ev.Button);
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
