using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public static class EditorCreateMenu
{
    public static void Register(NodeCreationDescriptor descriptor) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_REGISTER, EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<NodeCreationDescriptor> GetNodeEntries() =>
        EditorApi.Invoke<IReadOnlyList<NodeCreationDescriptor>>(
            EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_GET_NODE_ENTRIES
        );
}
