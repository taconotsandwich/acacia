namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    public unsafe AudioListenerSelection Listeners
    {
        get
        {
            ThrowIfInvalid();
            byte mask = 0,
                blend = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_listeners(Id.NativeValue, (IntPtr)(&mask), (IntPtr)(&blend)),
                "Voice listener read failed"
            );
            return new(mask, (AudioListenerBlend)blend);
        }
        set
        {
            value.Validate();
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_listeners(Id.NativeValue, value.Mask, (byte)value.Blend),
                "Voice listener update failed"
            );
        }
    }
}
