namespace Acacia.Editor;

internal interface IEditorBridge
{
    T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments);

    void Invoke(string api, IReadOnlyDictionary<string, object?> arguments);
}
