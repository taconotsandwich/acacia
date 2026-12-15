namespace Acacia.Editor;

internal interface IEditorHost
{
    EditorHostResponse Dispatch(EditorHostRequest request);
}
