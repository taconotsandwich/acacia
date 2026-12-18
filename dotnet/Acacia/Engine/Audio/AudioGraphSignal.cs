namespace Acacia.Engine.Audio;

public readonly record struct AudioGraphSignal(AudioGraphSignalKind Kind, ushort Channels = 0)
{
    public static AudioGraphSignal Float => new(AudioGraphSignalKind.Float);
    public static AudioGraphSignal Integer => new(AudioGraphSignalKind.Integer);
    public static AudioGraphSignal Boolean => new(AudioGraphSignalKind.Boolean);
    public static AudioGraphSignal Trigger => new(AudioGraphSignalKind.Trigger);

    public static AudioGraphSignal Audio(ushort channels) => new(AudioGraphSignalKind.Audio, channels);

    internal Dictionary<string, object> ToValue()
    {
        EnumGuards.ThrowIfUndefined(Kind, nameof(Kind));
        var value = AudioSourceGraphNode.Table(("type", Kind.ToString().ToLowerInvariant()));
        if (Kind == AudioGraphSignalKind.Audio)
            value.Add("channels", Channels);
        else if (Channels != 0)
            throw new ArgumentException("Only audio signals have channels.");
        return value;
    }
}
