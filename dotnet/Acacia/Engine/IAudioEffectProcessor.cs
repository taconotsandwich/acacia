using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal interface IAudioEffectProcessor : IAudioProcessor
{
    /// <summary>Data is borrowed for this call only. Defaults are applied before processing.</summary>
    void SetParameter(int index, AudioEffectParameterValueView value);
}
