using Acacia.Engine;

namespace Acacia.Testing;

internal interface ITestEventProbe : IDisposable
{
    void Capture();
}
