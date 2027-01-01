namespace Acacia.Engine.Persistence;

/// <summary>
/// A subscription to one options type, which <see cref="Options.OnChanged{T}"/> returns and
/// <see cref="Options.RemoveOnChanged"/> takes. The default handle is no subscription.
/// </summary>
public readonly record struct OptionsChangedHandle
{
    internal OptionsChangedHandle(ulong id) => Id = id;

    internal ulong Id { get; }
}
