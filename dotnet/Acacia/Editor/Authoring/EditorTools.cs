using System.Reflection;
using Acacia.Editor.Viewports;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public static class EditorTools
{
    // Tools are declared with [EditorTool]; the declaration table registers them.
    internal static void Register(EditorToolDescriptor descriptor) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_EDITOR_TOOLS_REGISTER, EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<EditorToolDescriptor> GetRegisteredTools() =>
        EditorApi.Invoke<IReadOnlyList<EditorToolDescriptor>>(EditorRoutes.AUTHORING_EDITOR_TOOLS_GET_REGISTERED_TOOLS);

    /// <summary>
    /// Make the declared tool <typeparamref name="TTool"/> the active viewport
    /// tool. Its OnActivated runs before the next frame; a tool whose
    /// component target the selection does not hold is refused.
    /// </summary>
    public static void SetActive<TTool>()
        where TTool : EditorTool
    {
        var attribute = typeof(TTool).GetCustomAttribute<EditorToolAttribute>()
            ?? throw new ArgumentException(
                $"'{typeof(TTool).FullName}' has no [EditorTool] attribute, so it is not a declared tool."
            );
        SetActive(new ViewportTool(attribute.Id));
    }

    /// <summary>Make <paramref name="tool"/>, a built-in or declared tool, the active viewport tool.</summary>
    public static void SetActive(ViewportTool tool) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_EDITOR_TOOLS_SET_ACTIVE, EditorApi.Arg("tool", tool.Id));
}
