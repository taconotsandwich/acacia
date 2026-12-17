namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the file_path argument of the field attribute.")]
public sealed class FilePathAttribute : Attribute
{
    public string Filter { get; }

    public FilePathAttribute(string filter = "")
    {
        Filter = filter;
    }
}
