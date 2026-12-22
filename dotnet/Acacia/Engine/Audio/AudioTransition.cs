namespace Acacia.Engine.Audio;

/// <summary>
/// A music transition, named once and then passed to <see cref="AudioEventInstance.TriggerTransition"/>. Declare
/// each one as a <c>static readonly</c> field so its name is checked once and every caller agrees on it.
/// </summary>
public readonly struct AudioTransition
{
    private readonly byte[]? _utf8;

    /// <summary>Names the transition as the audio event declares it.</summary>
    /// <exception cref="ArgumentNullException"><paramref name="name"/> is <see langword="null"/>.</exception>
    /// <exception cref="ArgumentException"><paramref name="name"/> is empty, whitespace or invalid UTF-16.</exception>
    public AudioTransition(string name)
    {
        _utf8 = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        Name = name;
    }

    /// <summary>The transition's name.</summary>
    public string Name { get; }

    public override string ToString() => Name;

    /// <summary>The name encoded once, for every native call that passes it.</summary>
    internal byte[] Utf8() =>
        _utf8 ?? throw new ArgumentNullException(nameof(Name), "A default AudioTransition names no transition.");
}
