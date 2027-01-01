namespace Acacia.Engine.Input;

/// <summary>Names one action of the project's input assets, whoever plays it.</summary>
/// <param name="Value">The xxh64 of the action's key.</param>
public readonly record struct ActionId(ulong Value);
