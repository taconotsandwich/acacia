using System.Runtime.InteropServices;
using System.Text;
using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace Acacia.Editor;

internal interface IEditorHostTransport
{
    string Dispatch(string requestJson);
}
