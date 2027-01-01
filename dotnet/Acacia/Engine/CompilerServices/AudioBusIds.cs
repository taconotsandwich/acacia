using System.ComponentModel;
using Acacia.Engine.Audio;

namespace Acacia.Engine.CompilerServices;

/// <summary>The bus ids the generated bus class of a project holds.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class AudioBusIds
{
    /// <summary>The id the project's mixer settings give a bus.</summary>
    public static AudioBusId FromSettings(uint value) => new(value);
}
