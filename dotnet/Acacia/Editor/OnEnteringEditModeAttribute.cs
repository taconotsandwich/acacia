using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Editor;

/// <summary>Runs once the editor is back in edit mode after Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnEnteringEditModeAttribute : Attribute
{
}
