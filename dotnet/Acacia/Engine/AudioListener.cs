namespace Acacia.Engine;

/// <summary>Spatial audio listener component attached to a node.</summary>
public sealed class AudioListener : Component3D
{
    internal AudioListener(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Listener volume multiplier.</summary>
    public float Volume
    {
        get => NativeMethods.acacia_audio_listener_get_volume(Entity.Inner);
        set
        {
            StatusCode status = NativeMethods.acacia_audio_listener_set_volume(Entity.Inner, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio listener volume change failed", status));
        }
    }
}
