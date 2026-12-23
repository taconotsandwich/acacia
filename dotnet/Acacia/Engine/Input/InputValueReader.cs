namespace Acacia.Engine.Input;

/// <summary>Reads a typed value from a tagged input value.</summary>
[NoRustTwin("Rust reads a value type through the InputActionValue trait; C# passes the read as a delegate.")]
public delegate bool InputValueReader<T>(InputValue value, out T result);
