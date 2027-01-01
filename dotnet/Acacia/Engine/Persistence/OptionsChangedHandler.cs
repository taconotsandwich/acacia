namespace Acacia.Engine.Persistence;

/// <summary>Hears of a save of <typeparamref name="T"/>, with its own copy of the options.</summary>
public delegate void OptionsChangedHandler<T>(T options)
    where T : class, new();
