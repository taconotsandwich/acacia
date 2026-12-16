namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class FilePathAttribute : Attribute
{
    public string Filter { get; }

    public FilePathAttribute(string filter = "")
    {
        Filter = filter;
    }
}
