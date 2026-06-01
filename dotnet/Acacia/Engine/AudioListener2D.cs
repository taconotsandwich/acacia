namespace Acacia.Engine;

/// <summary>Spatial audio listener 2D 3D component attached to a node.</summary>
public sealed class AudioListener2D : Component2D
{
    internal AudioListener2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>Listener volume multiplier.</summary>
    public float Volume
    {
        get => NativeMethods.acacia_audio_listener2d_get_volume(Entity.Inner);
        set
        {
            StatusCode status = NativeMethods.acacia_audio_listener2d_set_volume(Entity.Inner, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio listener volume change failed", status));
        }
    }
}
