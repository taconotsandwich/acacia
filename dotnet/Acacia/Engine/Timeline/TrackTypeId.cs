namespace Acacia.Engine.Timeline;

/// <summary>
/// Stable identifier for a registered track type. Values are assigned by
/// <c>acacia-bindgen</c> via <c>timeline.toml</c> and emitted into
/// <c>TrackTypeIds.g.cs</c>; this hand-written struct is the typed wrapper that
/// surfaces those ids to runtime code.
/// </summary>
/// <remarks>
/// <para>
/// The integer value of zero is reserved as "unbound" -- it denotes a track that has not yet
/// been linked to a binder by the timeline registry.
/// </para>
/// <para>
/// Spec: the design notes section 7.
/// </para>
/// </remarks>
public readonly record struct TrackTypeId(uint Value)
{
    /// <summary>Sentinel for an unbound track type. Used as a default initializer.</summary>
    public static TrackTypeId Unbound => new(0);

    /// <summary>True if this id is the unbound sentinel.</summary>
    public bool IsUnbound => Value == 0;
}
