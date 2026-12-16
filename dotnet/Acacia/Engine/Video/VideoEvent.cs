#nullable enable

namespace Acacia.Engine.Video;

public readonly struct VideoEvent
{
    internal VideoEvent(
        VideoEventKind kind,
        EntityRef entity,
        VideoSurface surface,
        bool surfaceIsStable,
        uint generation,
        VideoPlaybackError? error
    )
    {
        Kind = kind;
        Entity = entity;
        Surface = surface;
        SurfaceIsStable = surfaceIsStable;
        Generation = generation;
        Error = error;
    }

    public VideoEventKind Kind { get; }

    /// <summary>The canvas the surface lives on.</summary>
    public EntityRef Entity { get; }

    /// <summary>Which video surface this is about.</summary>
    public VideoSurface Surface { get; }

    /// <summary>
    /// Whether <see cref="Surface"/> survives an edit to the document. False
    /// means the element carries no authored id, so it is named by where it
    /// sits and reordering the document moves the name with it -- worth
    /// comparing within a frame, never worth storing.
    /// </summary>
    public bool SurfaceIsStable { get; }

    /// <summary>
    /// Which of the surface's sources this is about, counting from one. Zero
    /// means none ever loaded. An event drained a frame late is otherwise
    /// indistinguishable from one about the clip that replaced it.
    /// </summary>
    public uint Generation { get; }

    /// <summary>
    /// The failure, when <see cref="Kind"/> is <see cref="VideoEventKind.Error"/>.
    /// Null for every other event.
    /// </summary>
    public VideoPlaybackError? Error { get; }

    public Node? Node => Entity.Node;
}
