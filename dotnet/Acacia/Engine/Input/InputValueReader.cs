namespace Acacia.Engine.Input;

/// <summary>Reads a typed value from a tagged input value.</summary>
public delegate bool InputValueReader<T>(InputValue value, out T result);
