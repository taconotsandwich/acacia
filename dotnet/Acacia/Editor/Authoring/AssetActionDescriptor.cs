using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <summary>
/// An action offered on assets. <paramref name="CommandId"/> names the command
/// an <c>[MenuItem("Assets/...")]</c> runs; it is null for an action
/// registered with its own handler.
/// </summary>
public sealed record AssetActionDescriptor(
    string Id,
    string MenuPath,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    string IconId,
    int Order,
    string? CommandId = null
);
