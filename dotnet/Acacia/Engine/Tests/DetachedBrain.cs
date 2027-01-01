#nullable enable

using System.Reflection;
using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// A second, deliberately different brain used for swap and independence tests.
/// Its graph is a flat Patrol &lt;-&gt; Rest FSM.
/// </summary>
// This assembly is not woven, so the brain names the layout its engine base was woven with.
internal sealed partial class DetachedBrain : AgentBrain
{
    protected override ulong WovenScriptLayoutId =>
        typeof(AgentBrain).GetCustomAttribute<AcaciaWovenFieldsAttribute>()!.LayoutId;

    internal float LeafSeconds => DeltaTime;
}
