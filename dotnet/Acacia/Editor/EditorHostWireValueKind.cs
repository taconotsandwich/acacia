using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Launcher;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

internal enum EditorHostWireValueKind
{
    Null,
    Bool,
    I64,
    U64,
    F64,
    String,
    List,
    Object,
}
