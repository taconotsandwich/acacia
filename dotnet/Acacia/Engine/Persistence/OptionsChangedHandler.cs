namespace Acacia.Engine.Persistence;

public delegate void OptionsChangedHandler<T>(T options)
    where T : class, new();
