using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor;

internal sealed record Tilemap3DModelSource(string Path, string Source);
