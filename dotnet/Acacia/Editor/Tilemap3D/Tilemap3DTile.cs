namespace Acacia.Editor;

internal sealed record Tilemap3DTile(uint Id, string Name, Guid Preview, Tilemap3DPart[] Parts);
