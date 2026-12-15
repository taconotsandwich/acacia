using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// What a script's class attributes say about how the editor presents it:
    /// its Add Component menu path and order, whether it is left out of the
    /// menu, its documentation page, its icon and whether it is a selection
    /// base.
    /// </summary>
    internal sealed class ScriptPresentationInfo
    {
        public static readonly ScriptPresentationInfo Default = new ScriptPresentationInfo(
            null,
            0,
            false,
            null,
            Acacia.Tooling.EditorIcons.Script,
            false
        );

        /// <summary>The <c>[AddComponentMenu]</c> path, or null for none.</summary>
        public string? MenuPath { get; }
        public int MenuOrder { get; }
        public bool HideInMenu { get; }

        /// <summary>The <c>[HelpURL]</c> page, or null for none.</summary>
        public string? HelpUrl { get; }

        /// <summary>The editor icon name or project asset path.</summary>
        public string? Icon { get; }

        /// <summary>
        /// <c>[SelectionBase]</c>: a viewport click under the script's node
        /// selects that node first.
        /// </summary>
        public bool SelectionBase { get; }

        public ScriptPresentationInfo(
            string? menuPath,
            int menuOrder,
            bool hideInMenu,
            string? helpUrl,
            string? icon,
            bool selectionBase
        )
        {
            MenuPath = menuPath;
            MenuOrder = menuOrder;
            HideInMenu = hideInMenu;
            HelpUrl = helpUrl;
            Icon = icon;
            SelectionBase = selectionBase;
        }
    }
}
