namespace Acacia.Engine;

/// <summary>Spatial audio listener 2D component attached to a node.</summary>
public sealed partial class AudioListener2D : Component2D
{
    internal AudioListener2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>Listener slot this component drives, from zero to <see cref="Audio.MaxListeners"/> minus one.</summary>
    public int Index
    {
        get
        {
            int index = NativeMethods.acacia_audio_listener2d_get_index(Entity.Inner);
            if (index < 0 || index >= Audio.MaxListeners)
                throw new InvalidOperationException("Audio listener index read failed");
            return index;
        }
        set
        {
            Audio.RequireListenerIndex(value);
            AudioInterop.Check(NativeMethods.acacia_audio_listener2d_set_index(Entity.Inner, (byte)value), "Audio listener index change failed");
        }
    }

    /// <summary>Blend weight of this listener among the listeners a voice hears.</summary>
    public float Weight
    {
        get
        {
            float weight = NativeMethods.acacia_audio_listener2d_get_weight(Entity.Inner);
            if (!float.IsFinite(weight) || weight < 0)
                throw new InvalidOperationException("Audio listener weight read failed");
            return weight;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            AudioInterop.Check(NativeMethods.acacia_audio_listener2d_set_weight(Entity.Inner, value), "Audio listener weight change failed");
        }
    }

    /// <summary>Listener volume multiplier.</summary>
    public float Volume
    {
        get
        {
            float volume = NativeMethods.acacia_audio_listener2d_get_volume(Entity.Inner);
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
            return volume;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            StatusCode status = NativeMethods.acacia_audio_listener2d_set_volume(Entity.Inner, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio listener volume change failed", status));
        }
    }
}
