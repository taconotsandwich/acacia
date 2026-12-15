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

/// <summary>Runs when the editor is about to leave edit mode to enter Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnExitingEditModeAttribute : Attribute { }
