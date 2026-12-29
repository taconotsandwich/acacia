namespace Acacia.Editor.Authoring;

public static class EditorCreateMenu
{
    public static IDisposable Register(NodeCreationDescriptor descriptor) =>
        EditorApi.NativeHost.Declarations.RegisterCreateEntry(descriptor);

    public static IReadOnlyList<NodeCreationDescriptor> GetNodeEntries() =>
        EditorApi.Invoke<IReadOnlyList<NodeCreationDescriptor>>(RouteIds.EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES);
}
