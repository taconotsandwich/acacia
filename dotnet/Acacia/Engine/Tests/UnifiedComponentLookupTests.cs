using Xunit;

namespace Acacia.Engine.Tests;

// W7: top-level (non-`file`-scoped) so the BehaviourRegistrationGenerator
// can emit `script is Acacia.Engine.Tests.LookupScript`. `file`-scoped
// types are not visible across files and trip CS0234 in the generated
// `ScriptSerializer.g.cs`.
internal sealed partial class LookupScript : AcaciaScript
{
}

public class UnifiedComponentLookupTests
{
    [Fact]
    public void ComponentRegistry_ResolvesScriptsThroughUnifiedLookup()
    {
        Events.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };
        var script = new LookupScript
        {
            Entity = new EntityRef(entity),
            Transform = new Transform(entity),
        };

        try
        {
            ManagedComponentStore.Track(script);

            Assert.True(ComponentRegistry.TryGet<LookupScript>(entity, out var exact));
            Assert.Same(script, exact);

            Assert.True(ComponentRegistry.TryGet<AcaciaScript>(entity, out var scriptBase));
            Assert.Same(script, scriptBase);
        }
        finally
        {
            Events.ClearForTests();
        }
    }
}
