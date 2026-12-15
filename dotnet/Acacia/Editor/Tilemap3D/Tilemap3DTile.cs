using System.Text.Json;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor;

internal sealed record Tilemap3DTile(uint Id, string Name, Guid Preview, Tilemap3DPart[] Parts);
