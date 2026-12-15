namespace Acacia.Editor;

internal interface IEditorHostTransport
{
    string Dispatch(string requestJson);
}
