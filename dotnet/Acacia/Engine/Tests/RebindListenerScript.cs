using Acacia.Engine.Input;

namespace Acacia.Engine.Tests;

internal sealed partial class RebindListenerScript : AcaciaScript
{
    internal int Calls;

    internal void Finished(in InputRebind rebind) => Calls++;
}
