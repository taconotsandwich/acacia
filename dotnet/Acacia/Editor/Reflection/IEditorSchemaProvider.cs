using Acacia.Editor.Inspection;

namespace Acacia.Editor.Reflection;

/// <summary>Custom schema provider for editor-only reflection or plugin-defined inspector surfaces.</summary>
public interface IEditorSchemaProvider
{
    bool CanDescribe(Type type);

    ComponentSchema DescribeComponent(Type type);
}
