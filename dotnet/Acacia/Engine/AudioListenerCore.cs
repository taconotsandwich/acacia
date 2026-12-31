using Acacia.Engine.Audio;
using Acacia.Engine.Zones;

namespace Acacia.Engine;

internal sealed class AudioListenerCore(Entity entity, AudioListenerVtable vtable)
{
    internal int Index
    {
        get
        {
            int index = vtable.GetIndex(entity);
            if (index < 0 || index >= Audio.Audio.MaxListeners)
                throw new InvalidOperationException("Audio listener index read failed");
            return index;
        }
        set
        {
            if (value < 0 || value >= Audio.Audio.MaxListeners)
                throw new ArgumentOutOfRangeException(nameof(value));
            AudioInterop.Check(vtable.SetIndex(entity, (byte)value), "Audio listener index change failed");
        }
    }

    internal float Weight
    {
        get
        {
            float weight = vtable.GetWeight(entity);
            if (!float.IsFinite(weight) || weight < 0)
                throw new InvalidOperationException("Audio listener weight read failed");
            return weight;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            AudioInterop.Check(vtable.SetWeight(entity, value), "Audio listener weight change failed");
        }
    }

    internal float Volume
    {
        get
        {
            float volume = vtable.GetVolume(entity);
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
            return volume;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            AudioInterop.Check(vtable.SetVolume(entity, value), "Audio listener volume change failed");
        }
    }

    internal unsafe ZoneLayerMask ZoneLayers
    {
        get
        {
            uint layers;
            AudioInterop.Check(
                vtable.GetZoneLayers(entity, (IntPtr)(&layers)),
                "Audio listener zone layers read failed"
            );
            return new ZoneLayerMask(layers);
        }
        set =>
            AudioInterop.Check(vtable.SetZoneLayers(entity, value.Value), "Audio listener zone layers change failed");
    }
}
