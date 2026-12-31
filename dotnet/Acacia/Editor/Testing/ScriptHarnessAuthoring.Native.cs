using Acacia.Engine;
using Acacia.Testing;

namespace Acacia.Editor.Testing;

// The authoring against a native engine library.
public static partial class ScriptHarnessAuthoring
{
    extension(ScriptHarness harness)
    {
        /// <summary>
        /// Add a <typeparamref name="T"/> to <paramref name="node"/>, every field at its default, the way the
        /// editor adds a component it authors, and return it.
        /// </summary>
        /// <remarks>
        /// <typeparamref name="T"/> must be an engine component that the enabled packages register for nodes.
        /// A script is attached with <see cref="ScriptHarness.Attach{T}(Node, T)"/> instead. Only an engine
        /// library built for tests with the editor's authoring carries the native half.
        /// </remarks>
        public T AddComponent<T>(Node node)
            where T : Component
        {
            ArgumentNullException.ThrowIfNull(node);
            if (!ComponentRegistry.TryGetKind(typeof(T), out ManagedComponentKind kind))
                throw new ArgumentException(
                    $"`{typeof(T).FullName}` is no engine component; attach a script with Attach instead.",
                    nameof(T)
                );
            harness.Finish(
                NativeMethods.acacia_script_harness_add_component(harness.Handle, node.Inner, (uint)kind),
                nameof(AddComponent)
            );
            return node.Require<T>();
        }
    }
}
