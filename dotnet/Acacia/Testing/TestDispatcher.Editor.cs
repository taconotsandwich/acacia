using System.Reflection;
using System.Runtime.Loader;
using System.Text.Json;

namespace Acacia.Testing;

public sealed partial class TestDispatcher
{
    private static Func<IDisposable>? CreateEditorScope(JsonElement request)
    {
        if (
            !request.TryGetProperty("editor_callback", out JsonElement pointer)
            || pointer.ValueKind == JsonValueKind.Null
        )
            return null;
#if ACACIA_EDITOR
        nint callback = checked((nint)pointer.GetUInt64());
        AssemblyLoadContext context = AssemblyLoadContext.GetLoadContext(typeof(TestDispatcher).Assembly)
            ?? throw new InvalidOperationException("The project test assembly has no load context.");
        Assembly editor = context.LoadFromAssemblyName(new AssemblyName("Acacia.Editor"));
        Type host = editor.GetType("Acacia.Editor.ProjectTestEditorHost", throwOnError: true)!;
        MethodInfo create = host.GetMethod("CreateScope", BindingFlags.Public | BindingFlags.Static)
            ?? throw new InvalidOperationException("The loaded editor assembly has no project test transport.");
        return create.CreateDelegate<Func<nint, Func<IDisposable>>>()(callback);
#else
        throw new NotSupportedException("Editor transport capability requires an editor test build.");
#endif
    }
}
