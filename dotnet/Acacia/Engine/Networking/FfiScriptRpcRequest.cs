using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiScriptRpcRequest
{
    public ulong Entity;
    public ulong ScriptType;
    public ulong Attachment;
    public ulong Method;
    public ulong Recipient;
    public uint Target;
}
