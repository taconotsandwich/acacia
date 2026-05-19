namespace Acacia.Engine;

/// <summary>An asset that contains a collection of input action maps, loaded from an action map definition file.</summary>
public class InputActionMapAsset : AcaciaData
{
    /// <summary>Finds an input action by its path within this map asset.</summary>
    public InputAction GetAction(string path, InputValueKind valueKind)
    {
        return Input.ResolveAction(path, valueKind);
    }

    /// <summary>Finds a typed input action by its path within this map asset.</summary>
    public InputAction<T> GetAction<T>(string path, InputValueType<T> valueType)
    {
        return Input.ResolveAction(path, valueType);
    }
}
