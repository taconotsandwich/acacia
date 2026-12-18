#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>Named spatial audio room sharing its boundary with a co-located zone.</summary>
public sealed partial class AudioRoom : Component
{
    internal AudioRoom(EntityRef entity) => Entity = entity;

    /// <summary>Room identifier referenced by <see cref="AudioPortal"/> connections.</summary>
    public string Name
    {
        get =>
            AudioInterop.ReadEntityString(
                Entity.Inner,
                NativeMethods.acacia_audio_room_get_name,
                "Audio room name read failed"
            );
        set =>
            AudioInterop.WriteEntityString(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_room_set_name,
                "Audio room name write failed"
            );
    }

    /// <summary>Optional ambient room tone asset reference.</summary>
    public string? RoomTone
    {
        get =>
            AudioInterop.ReadOptionalEntityString(
                Entity.Inner,
                NativeMethods.acacia_audio_room_get_room_tone,
                "Audio room tone read failed"
            );
        set =>
            AudioInterop.WriteOptionalEntityString(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_room_set_room_tone,
                "Audio room tone write failed"
            );
    }

    /// <summary>Gain multiplier applied to <see cref="RoomTone"/>.</summary>
    public float RoomToneVolume
    {
        get =>
            AudioInterop.ReadEntityFloat(
                Entity.Inner,
                NativeMethods.acacia_audio_room_get_room_tone_volume,
                "Audio room tone volume read failed"
            );
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            AudioInterop.WriteEntityFloat(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_room_set_room_tone_volume,
                "Audio room tone volume write failed"
            );
        }
    }

    /// <summary>Optional acoustic material asset reference for room walls.</summary>
    public string? WallMaterial
    {
        get =>
            AudioInterop.ReadOptionalEntityString(
                Entity.Inner,
                NativeMethods.acacia_audio_room_get_wall_material,
                "Audio room wall material read failed"
            );
        set =>
            AudioInterop.WriteOptionalEntityString(
                Entity.Inner,
                value,
                NativeMethods.acacia_audio_room_set_wall_material,
                "Audio room wall material write failed"
            );
    }

    /// <summary>Validate this room's fields against the audio schema constraints.</summary>
    public void Validate() =>
        AudioInterop.Check(NativeMethods.acacia_audio_room_validate(Entity.Inner), "Audio room validation failed");
}
