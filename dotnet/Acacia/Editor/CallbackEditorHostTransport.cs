using System.Text;

namespace Acacia.Editor;

internal sealed unsafe class CallbackEditorHostTransport(Func<nint> callback) : IEditorHostTransport
{
    public string Dispatch(string requestJson)
    {
        var address = callback();
        if (address == 0)
            return """
                {"value":null,"error":{"kind":"MissingRoute","message":"The editor host is not available on this thread."},"message":"","refreshHints":[]}
                """;
        var dispatch = (delegate* unmanaged[Cdecl]<nint, int, nint, int, int>)address;
        byte[] request = Encoding.UTF8.GetBytes(requestJson);
        int required;
        fixed (byte* input = request)
            required = dispatch((nint)input, request.Length, 0, 0);
        if (required <= 0 || required > 16 * 1024 * 1024)
            throw new InvalidOperationException($"Editor transport returned invalid response length {required}.");
        byte[] response = new byte[required];
        fixed (byte* output = response)
        {
            int copied = dispatch(0, 0, (nint)output, response.Length);
            if (copied != required)
                throw new InvalidOperationException("Editor transport response changed while being copied.");
        }
        return Encoding.UTF8.GetString(response);
    }
}
