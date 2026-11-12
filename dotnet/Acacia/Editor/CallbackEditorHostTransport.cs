using System.Text;

namespace Acacia.Editor;

/// <summary>The native editor host's dispatch callback, or null when none is bound.</summary>
internal unsafe delegate delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> EditorHostDispatchSource();

internal sealed unsafe class CallbackEditorHostTransport(EditorHostDispatchSource callback) : IEditorHostTransport
{
    public string Dispatch(string requestJson)
    {
        var dispatch = callback();
        if (dispatch == null)
            return """
                {"value":null,"error":{"kind":"MissingRoute","message":"The editor host is not available on this thread."},"message":"","refreshHints":[]}
                """;
        byte[] request = Encoding.UTF8.GetBytes(requestJson);
        int required;
        fixed (byte* input = request)
            required = dispatch(input, request.Length, null, 0);
        if (required <= 0 || required > 16 * 1024 * 1024)
            throw new InvalidOperationException($"Editor transport returned invalid response length {required}.");
        byte[] response = new byte[required];
        fixed (byte* output = response)
        {
            int copied = dispatch(null, 0, output, response.Length);
            if (copied != required)
                throw new InvalidOperationException("Editor transport response changed while being copied.");
        }
        return Encoding.UTF8.GetString(response);
    }
}
