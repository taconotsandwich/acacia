using Acacia.Engine;
using Acacia.Testing;

namespace Acacia.Editor.Testing;

// The authoring in a browser build, where no harness can be made.
public static partial class ScriptHarnessAuthoring
{
    extension(ScriptHarness harness)
    {
        /// <summary>Not supported in a browser build, as <see cref="ScriptHarness"/> is not.</summary>
        /// <exception cref="PlatformNotSupportedException">Always.</exception>
        public T AddComponent<T>(Node node)
            where T : Component => throw ScriptHarness.Unsupported();
    }
}
