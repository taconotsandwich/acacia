#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>
/// What a source graph pin carries. Audio pins carry 1..=64 channels; value pins carry one typed value per sample;
/// triggers carry at most one pulse per sample. There are no implicit conversions.
/// </summary>
public abstract record AudioGraphSignal
{
    private AudioGraphSignal() { }

    public sealed record Audio(ushort Channels) : AudioGraphSignal;

    public sealed record Float : AudioGraphSignal;

    public sealed record Integer : AudioGraphSignal;

    public sealed record Boolean : AudioGraphSignal;

    public sealed record Trigger : AudioGraphSignal;

    internal Dictionary<string, object> ToValue() =>
        this switch
        {
            Audio audio => AudioSourceGraphNode.Table(("type", "audio"), ("channels", audio.Channels)),
            Float => AudioSourceGraphNode.Table(("type", "float")),
            Integer => AudioSourceGraphNode.Table(("type", "integer")),
            Boolean => AudioSourceGraphNode.Table(("type", "boolean")),
            Trigger => AudioSourceGraphNode.Table(("type", "trigger")),
            _ => throw new InvalidOperationException("Unknown graph signal."),
        };

    /// <summary>The signal a layout or an inspection names, or null for a name that does not exist.</summary>
    internal static AudioGraphSignal? Parse(string type, Func<ushort> channels) =>
        type switch
        {
            "audio" => new Audio(channels()),
            "float" => new Float(),
            "integer" => new Integer(),
            "boolean" => new Boolean(),
            "trigger" => new Trigger(),
            _ => null,
        };
}
