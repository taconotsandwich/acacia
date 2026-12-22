namespace Acacia.Editor.Authoring;

public static class EditorCreateMenu
{
    public static void Register(NodeCreationDescriptor descriptor) =>
        EditorApi.Invoke(Routes.EDITOR_WINDOW_CREATE_MENU_REGISTER, EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<NodeCreationDescriptor> GetNodeEntries() =>
        EditorApi.Invoke<IReadOnlyList<NodeCreationDescriptor>>(
            Routes.EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES
        );
}
