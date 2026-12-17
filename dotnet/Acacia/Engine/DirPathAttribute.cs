namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the folder_path argument of the field attribute.")]
public sealed class DirPathAttribute : Attribute { }
