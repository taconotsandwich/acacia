namespace Acacia.Engine.Audio;

public enum AudioBackend : byte
{
    CoreAudio = 0,
    Wasapi = 1,
    Alsa = 2,
    AAudio = 3,
    WebAudio = 4,
    Asio = 5,
    Jack = 6,
    PipeWire = 7,
    PulseAudio = 8,
    Phase = 9,
}
