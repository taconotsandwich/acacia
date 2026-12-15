using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Authoring;

/// <summary>A declared tool and how to create it.</summary>
internal sealed record EditorToolEntry(EditorToolDescriptor Descriptor, Func<EditorTool> Create);
