namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no reference attribute; the field type carries the reference.")]
public sealed class ReferenceAttribute : Attribute { }
