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

/// <summary>The code and play-mode lifecycle points a static hook can run at.</summary>
public enum EditorHook
{
    CodeDeinitializing,
    CodeUnloading,
    CodeLoaded,
    CodeInitializing,
    ExitingEditMode,
    ExitingPlayMode,
    EnteringEditMode,
}
