namespace Acacia.Editor.Authoring;

public static class NodeCreationRegistry
{
    public static IDisposable Register(NodeCreationDescriptor descriptor) =>
        EditorApi.NativeHost.Declarations.RegisterCreateEntry(descriptor);

    public static IReadOnlyList<NodeCreationDescriptor> GetAll() =>
        EditorApi.Invoke<IReadOnlyList<NodeCreationDescriptor>>(RouteIds.EDITOR_WINDOW_CREATE_MENU_GET_NODE_ENTRIES);
}
