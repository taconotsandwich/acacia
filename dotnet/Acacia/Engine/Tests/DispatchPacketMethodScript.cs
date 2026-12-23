using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketMethodScript : AcaciaScript, IGeneratedScriptMethods
{
    protected override ulong WovenScriptLayoutId => 0xda03;
    internal int Calls;
    internal bool Throw;
    internal byte[] Arguments = [];

    public void InvokeScriptMethod(ulong methodId, ReadOnlySpan<byte> arguments)
    {
        Assert.Same(this, Current);
        Assert.Equal(ulong.MaxValue, methodId);
        Calls++;
        Arguments = arguments.ToArray();
        if (Throw)
            throw new InvalidOperationException("contained method failure");
    }
}
