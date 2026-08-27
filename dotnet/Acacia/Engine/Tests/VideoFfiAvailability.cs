namespace Acacia.Engine.Tests;

/// <summary>
/// Detects whether the video FFI is reachable from the loaded
/// <c>acacia_ffi</c> library. The whole surface is behind one Cargo feature, so
/// a runtime built without it exports none of these three rather than some;
/// they are probed together for that reason. Under
/// <c>ACACIA_REQUIRE_NATIVE_FFI=1</c> a missing export fails the run instead of
/// skipping, which is what keeps a feature dropped from the native build from
/// reading as a green suite.
/// </summary>
internal static class VideoFfiAvailability
{
    public static bool EventsAreAvailable => NativeFfiFixture.IsAvailable(
        "video.events",
        "acacia_video_events_read",
        "acacia_video_event_message",
        "acacia_video_surface_token");

    public static bool ControlIsAvailable => NativeFfiFixture.IsAvailable(
        "video.control",
        "acacia_video_read_snapshot",
        "acacia_video_snapshot_message",
        "acacia_video_play",
        "acacia_video_set_source");
}
