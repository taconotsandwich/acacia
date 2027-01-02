using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Timeline <c>.acaciadata</c> documents as the editor writes them, and the importer's bake of
/// them: the whole TOML document, <c>type</c> tag included, encoded as one binary value table.
/// </summary>
internal static class TimelineAuthoredDocuments
{
    /// <summary>
    /// <c>create_timeline_asset</c>, then <c>timeline_add_track</c> and <c>timeline_add_clip</c> for
    /// each transform track type, in the exact text the editor's <c>toml_edit</c> writer produces.
    /// </summary>
    internal const string EditorAuthored = """
        type = "acacia.timeline.timeline"
        schema = "acacia.timeline"
        duration = 4
        markers = []
        groups = []

        [[bindings]]
        id = "Cube"
        kind = "Entity"
        required = true

        [[tracks]]
        id = "track-1a2b3c4d"
        name = "Position"
        type = "Transform3DPosition"
        binding = "Cube"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-5e6f7a8b"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [0.0, 2.0, 0.0] }]

        [[tracks]]
        id = "track-2b3c4d5e"
        name = "Rotation"
        type = "Transform3DRotation"
        binding = "Cube"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-6f7a8b9c"
        start = 1.0
        duration = 2.5
        interpolation = "Linear"
        keyframes = [
            { time = 0.0, value = [0.0, 0.0, 0.0, 1.0] },
            { time = 2.5, value = [0.0, 0.7071067690849304, 0.0, 0.7071067690849304] },
        ]

        [[tracks]]
        id = "track-3c4d5e6f"
        name = "Scale"
        type = "Transform3DScale"
        binding = "Cube"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-7a8b9c0d"
        start = 0.5
        duration = 3.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [1.0, 1.0, 1.0] }, { time = 3.0, value = [1.5, 1.5, 1.5] }]
        """;

    /// <summary>
    /// The editor-authored tracks plus a slot of every binding kind, clip timing options, a marker
    /// and a group. The editor does not author markers, groups or non-entity slots yet, so those
    /// use the loader schema.
    /// </summary>
    internal const string FullSchema = """
        type = "acacia.timeline.timeline"
        schema = "acacia.timeline"
        duration = 4

        [[bindings]]
        id = "Cube"
        kind = "Entity"
        required = true

        [[bindings]]
        id = "Rig"
        kind = "CameraRig"
        required = true

        [[bindings]]
        id = "Director"
        kind = "TimeControl"
        required = true

        [[bindings]]
        id = "Prop"
        kind = "Asset"
        required = true

        [[bindings]]
        id = "Intro"
        kind = "Timeline"
        required = true

        [[tracks]]
        id = "track-1a2b3c4d"
        name = "Position"
        type = "Transform3DPosition"
        binding = "Cube"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-5e6f7a8b"
        start = 0.0
        duration = 2.0
        speed = 1.5
        blend_in = 0.5
        blend_in_curve = "InOutQuad"
        pre_extrapolation = "Clamp"
        post_extrapolation = "Loop"
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [0.0, 2.0, 0.0] }]

        [[tracks]]
        id = "track-2b3c4d5e"
        name = "Rotation"
        type = "Transform3DRotation"
        binding = "Cube"
        muted = true
        locked = true

        [[tracks.clips]]
        id = "clip-6f7a8b9c"
        start = 1.0
        duration = 2.5
        interpolation = "Linear"
        keyframes = [
            { time = 0.0, value = [0.0, 0.0, 0.0, 1.0] },
            { time = 2.5, value = [0.0, 0.7071067690849304, 0.0, 0.7071067690849304] },
        ]

        [[markers]]
        id = "marker-0c1d2e3f"
        type = "Signal"
        time = 1.5
        binding = "Cube"
        payload = { cue = "door" }

        [[groups]]
        id = "group-4a5b6c7d"
        name = "Cube transform"
        tracks = ["track-1a2b3c4d", "track-2b3c4d5e"]
        """;

    /// <summary>
    /// One track of each generated property track type in <see cref="TimelinePropertyTrackTests"/>,
    /// named by the track class's full type name and laid out like <see cref="EditorAuthored"/>.
    /// Every clip covers [0, 2) with a linear curve between two keyframes.
    /// </summary>
    internal const string PropertyTracks = """
        type = "acacia.timeline.timeline"
        schema = "acacia.timeline"
        duration = 2
        markers = []
        groups = []

        [[bindings]]
        id = "Lamp"
        kind = "Entity"
        required = true

        [[tracks]]
        id = "track-intensity"
        name = "Intensity"
        type = "Acacia.Engine.Tests.LampIntensityTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-intensity"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = 0.0 }, { time = 2.0, value = 4.0 }]

        [[tracks]]
        id = "track-offset"
        name = "Offset"
        type = "Acacia.Engine.Tests.LampOffsetTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-offset"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [0.0, 0.0] }, { time = 2.0, value = [2.0, -4.0] }]

        [[tracks]]
        id = "track-drift"
        name = "Drift"
        type = "Acacia.Engine.Tests.LampDriftTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-drift"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [2.0, 4.0, 6.0] }]

        [[tracks]]
        id = "track-channels"
        name = "Channels"
        type = "Acacia.Engine.Tests.LampChannelsTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-channels"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 0.0] }, { time = 2.0, value = [2.0, 4.0, 6.0, 8.0] }]

        [[tracks]]
        id = "track-spin"
        name = "Spin"
        type = "Acacia.Engine.Tests.LampSpinTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-spin"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 2.0, value = [0.0, 1.0, 0.0, 0.0] }]

        [[tracks]]
        id = "track-tint"
        name = "Tint"
        type = "Acacia.Engine.Tests.LampTintTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-tint"
        start = 0.0
        duration = 2.0
        interpolation = "Linear"
        keyframes = [{ time = 0.0, value = [1.0, 0.5, 0.25, 0.0] }, { time = 2.0, value = [1.0, 0.5, 0.25, 1.0] }]
        """;

    /// <summary>
    /// One track of each discrete generated property track type in <see cref="TimelinePropertyTrackTests"/>,
    /// laid out like <see cref="PropertyTracks"/>. Every clip covers [0, 2) with keys at 0, 1 and 1.5
    /// and leaves the interpolation mode out, as a discrete value only steps.
    /// </summary>
    internal const string DiscreteTracks = """
        type = "acacia.timeline.timeline"
        schema = "acacia.timeline"
        duration = 2
        markers = []
        groups = []

        [[bindings]]
        id = "Lamp"
        kind = "Entity"
        required = true

        [[tracks]]
        id = "track-lit"
        name = "Lit"
        type = "Acacia.Engine.Tests.LampLitTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-lit"
        start = 0.0
        duration = 2.0
        keyframes = [{ time = 0.0, value = true }, { time = 1.0, value = false }, { time = 1.5, value = true }]

        [[tracks]]
        id = "track-level"
        name = "Level"
        type = "Acacia.Engine.Tests.LampLevelTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-level"
        start = 0.0
        duration = 2.0
        keyframes = [{ time = 0.0, value = 3 }, { time = 1.0, value = -2147483648 }, { time = 1.5, value = 2147483647 }]

        [[tracks]]
        id = "track-mode"
        name = "Mode"
        type = "Acacia.Engine.Tests.LampModeTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-mode"
        start = 0.0
        duration = 2.0
        keyframes = [{ time = 0.0, value = "On" }, { time = 1.0, value = "Off" }, { time = 1.5, value = "Blinking" }]

        [[tracks]]
        id = "track-glow"
        name = "Glow"
        type = "Acacia.Engine.Tests.LampGlowTrack"
        binding = "Lamp"
        muted = false
        locked = false

        [[tracks.clips]]
        id = "clip-glow"
        start = 0.0
        duration = 2.0
        keyframes = [
            { time = 0.0, value = "5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1" },
            { time = 1.0, value = "" },
            { time = 1.5, value = "0b7e9d24-6a13-4c5f-8e21-9d3a4b5c6d7e" },
        ]
        """;

    /// <summary>
    /// A document with one <paramref name="trackType"/> track holding one keyframe of
    /// <paramref name="value"/>, and <paramref name="clipSetting"/> as one more line of its clip.
    /// </summary>
    internal static string OneKeyframe(string trackType, string value, string clipSetting = "") => $$"""
        type = "acacia.timeline.timeline"
        schema = "acacia.timeline"
        duration = 1

        [[bindings]]
        id = "Lamp"
        kind = "Entity"
        required = true

        [[tracks]]
        id = "track-lamp"
        name = "Lamp"
        type = "{{trackType}}"
        binding = "Lamp"

        [[tracks.clips]]
        id = "clip-lamp"
        start = 0.0
        duration = 1.0
        {{clipSetting}}
        keyframes = [{ time = 0.0, value = {{value}} }]
        """;

    /// <summary>Encode <paramref name="toml"/> the way the importer bakes a typed data asset.</summary>
    internal static byte[] Bake(string toml) => BinaryValueWriter.EncodeTable(TimelineTomlText.Parse(toml)!);

    /// <summary>Hand the baked document to the data-asset reader under a new asset id.</summary>
    internal static AssetId Cache(string toml)
    {
        var id = AssetId.New();
        Assert.Equal(0, DataBridge.CacheDataAsset(id, Bake(toml)));
        return id;
    }
}
