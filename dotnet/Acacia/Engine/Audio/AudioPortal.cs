#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>Opening connecting two rooms or a room and outdoors using a co-located zone.</summary>
public sealed partial class AudioPortal : Component
{
    internal AudioPortal(EntityRef entity) => Entity = entity;

    /// <summary>Portal identifier.</summary>
    public string Name
    {
        get =>
            AudioInterop.ReadEntityString(
                Entity.Inner,
                NativeMethods.acacia_audio_portal_get_name,
                "Audio portal name read failed"
            );
        set =>
            AudioInterop.WriteEntityString(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_portal_set_name,
                "Audio portal name write failed"
            );
    }

    /// <summary>Room on the front side of this portal, or null for outdoors.</summary>
    public string? FrontRoom
    {
        get =>
            AudioInterop.ReadOptionalEntityString(
                Entity.Inner,
                NativeMethods.acacia_audio_portal_get_front_room,
                "Audio portal front room read failed"
            );
        set =>
            AudioInterop.WriteOptionalEntityString(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_portal_set_front_room,
                "Audio portal front room write failed"
            );
    }

    /// <summary>Room on the back side of this portal, or null for outdoors.</summary>
    public string? BackRoom
    {
        get =>
            AudioInterop.ReadOptionalEntityString(
                Entity.Inner,
                NativeMethods.acacia_audio_portal_get_back_room,
                "Audio portal back room read failed"
            );
        set =>
            AudioInterop.WriteOptionalEntityString(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_portal_set_back_room,
                "Audio portal back room write failed"
            );
    }

    /// <summary>Normalized opening factor in [0, 1].</summary>
    public float Openness
    {
        get =>
            AudioInterop.ReadEntityFloat(
                Entity.Inner,
                NativeMethods.acacia_audio_portal_get_openness,
                "Audio portal openness read failed"
            );
        set
        {
            AudioGuards.RequireUnitRange(value, nameof(value));
            AudioInterop.WriteEntityFloat(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_portal_set_openness,
                "Audio portal openness write failed"
            );
        }
    }

    /// <summary>Validate this portal's fields against the audio schema constraints.</summary>
    public void Validate() =>
        AudioInterop.Check(NativeMethods.acacia_audio_portal_validate(Entity.Inner), "Audio portal validation failed");
}
