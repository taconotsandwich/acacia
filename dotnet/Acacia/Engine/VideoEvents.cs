#nullable enable

namespace Acacia.Engine;

public enum VideoEventType : byte
{
    Started = 0,
    Finished = 1,
    LoopReached = 2,
    Error = 3,
}

public readonly struct VideoEvent
{
    internal VideoEvent(VideoEventType type, EntityRef entity, uint domIndex)
    {
        Type = type;
        Entity = entity;
        DomIndex = domIndex;
    }

    public VideoEventType Type { get; }
    public EntityRef Entity { get; }
    public uint DomIndex { get; }
    public Node? Node => Entity.Node;
}

public static class VideoEvents
{
    private static bool s_nativeEventsAvailable = true;

    public static IReadOnlyList<VideoEvent> DrainEvents()
    {
        if (!s_nativeEventsAvailable)
            return [];

        try
        {
            return DrainNativeEvents();
        }
        catch (EntryPointNotFoundException)
        {
            s_nativeEventsAvailable = false;
            return [];
        }
        catch (DllNotFoundException)
        {
            s_nativeEventsAvailable = false;
            return [];
        }
    }

    private static IReadOnlyList<VideoEvent> DrainNativeEvents()
    {
        const int ChunkSize = 64;
        var result = new List<VideoEvent>();
        Span<FfiVideoEvent> nativeEvents = stackalloc FfiVideoEvent[ChunkSize];

        while (true)
        {
            int count;
            unsafe
            {
                fixed (FfiVideoEvent* ptr = nativeEvents)
                    count = NativeMethods.acacia_video_events_read((nint)ptr, nativeEvents.Length);
            }

            if (count < 0)
                throw new InvalidOperationException("Native video event drain failed.");

            AppendNativeEvents(result, nativeEvents[..count]);

            if (count < ChunkSize)
                return result;
        }
    }

    internal static void DrainAndDispatch()
    {
        foreach (var videoEvent in DrainEvents())
            Events.Send(videoEvent);
    }

    internal static void DispatchNative(ReadOnlySpan<FfiVideoEvent> nativeEvents)
    {
        foreach (var videoEvent in ConvertNativeEvents(nativeEvents))
            Events.Send(videoEvent);
    }

    private static IReadOnlyList<VideoEvent> ConvertNativeEvents(ReadOnlySpan<FfiVideoEvent> nativeEvents)
    {
        var result = new List<VideoEvent>(nativeEvents.Length);
        AppendNativeEvents(result, nativeEvents);
        return result;
    }

    private static void AppendNativeEvents(List<VideoEvent> result, ReadOnlySpan<FfiVideoEvent> nativeEvents)
    {
        foreach (var native in nativeEvents)
        {
            var type = (VideoEventType)native.EventType;
            EnumGuards.ThrowIfUndefined(type, nameof(VideoEvent.Type));
            result.Add(new VideoEvent(
                type,
                new EntityRef(new Entity { Bits = native.Entity }),
                native.DomIndex));
        }
    }
}
