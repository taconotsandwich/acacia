namespace Acacia.Engine.Timeline;

/// <summary>
/// A track binder that holds assets for its track:
/// <see cref="TimelinePlayer.SetTimeline(TimelineAsset, TimelineBindingSet)"/> starts loading them
/// when it creates the binder, and the player releases them when it replaces the binder or is
/// destroyed.
/// </summary>
internal interface ITrackAssetOwner
{
    /// <summary>Start loading every asset <paramref name="track"/> references.</summary>
    void LoadAssets(TimelineTrack track);

    /// <summary>Release every asset this binder holds.</summary>
    void ReleaseAssets();
}
