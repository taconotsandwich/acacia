namespace Acacia.Engine.Audio;

/// <summary>
/// A VCA of the project's mixer, which finds one by its name. The value is the number of the Rust <c>AudioVcaId</c>;
/// zero is no VCA.
/// </summary>
public readonly record struct AudioVcaId
{
    internal AudioVcaId(uint value) => Value = value;

    public uint Value { get; }
}
