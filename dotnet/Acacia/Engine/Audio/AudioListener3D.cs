using Acacia.Engine.Zones;

namespace Acacia.Engine.Audio;

/// <summary>Spatial audio listener 3D component attached to a node.</summary>
public sealed partial class AudioListener3D : Component3D
{
    private static readonly AudioListenerVtable Vtable = new(
        NativeMethods.acacia_audio_listener3d_get_index,
        NativeMethods.acacia_audio_listener3d_set_index,
        NativeMethods.acacia_audio_listener3d_get_weight,
        NativeMethods.acacia_audio_listener3d_set_weight,
        NativeMethods.acacia_audio_listener3d_get_volume,
        NativeMethods.acacia_audio_listener3d_set_volume,
        NativeMethods.acacia_audio_listener3d_get_zone_layers,
        NativeMethods.acacia_audio_listener3d_set_zone_layers
    );

    private AudioListenerCore? _core;

    private AudioListenerCore Core => _core ??= new(Entity.Inner, Vtable);

    internal AudioListener3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Listener slot this component drives, from zero to <see cref="Audio.MaxListeners"/> minus one.</summary>
    public int Index
    {
        get => Core.Index;
        set => Core.Index = value;
    }

    /// <summary>Blend weight of this listener among the listeners a voice hears.</summary>
    public float Weight
    {
        get => Core.Weight;
        set => Core.Weight = value;
    }

    /// <summary>Listener volume multiplier.</summary>
    public float Volume
    {
        get => Core.Volume;
        set => Core.Volume = value;
    }

    /// <summary>Zone layers evaluated by this listener.</summary>
    public ZoneLayerMask ZoneLayers
    {
        get => Core.ZoneLayers;
        set => Core.ZoneLayers = value;
    }
}
