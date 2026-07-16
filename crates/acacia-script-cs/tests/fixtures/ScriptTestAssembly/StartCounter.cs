using Acacia.Engine;

namespace ScriptTestAssembly;

public class StartCounter : AcaciaScript, IStart
{
    public static int StartCount = 0;

    public void Start()
    {
        StartCount++;
    }
}
