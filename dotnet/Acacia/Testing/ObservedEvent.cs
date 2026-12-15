namespace Acacia.Testing;

public sealed record ObservedEvent<T>(T Value, ulong Frame, ulong FixedTick);
