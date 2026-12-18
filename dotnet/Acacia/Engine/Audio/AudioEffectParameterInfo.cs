namespace Acacia.Engine.Audio;

public sealed record AudioEffectParameterInfo(string Name, AudioEffectParameterShape Shape)
{
    internal static AudioEffectParameterInfo FromNative(
        string name,
        in FfiAudioEffectParameterInfo info,
        ReadOnlyMemory<byte> data
    ) => new(name, AudioEffectParameterShape.FromNative(in info, data));
}
