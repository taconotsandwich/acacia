// A FixedStep frame as an RPC argument. Each frame writes and reads itself as
// postcard, member by member, so the receiver checks every bool and press
// count a client sends; its layout hash joins the signature of an RPC that
// takes it, so peers whose maps differ disagree. The networking generator
// cannot see the frames this generator emits, so it asks FrameTypes which
// frames the project has.

using System.Linq;
using System.Text;

namespace Acacia.SourceGenerator
{
    /// <summary>A FixedStep frame the input generator emits, as the networking generator sees it.</summary>
    internal sealed class InputFrameType
    {
        public InputFrameType(string ns, string controls, string frame, ulong layoutHash)
        {
            Namespace = ns;
            Controls = controls;
            Frame = frame;
            LayoutHash = layoutHash;
        }

        public string Namespace { get; }

        /// <summary>
        /// The type named after the asset that holds the frame: the controls struct, or a static class
        /// on a server build.
        /// </summary>
        public string Controls { get; }
        public string Frame { get; }

        /// <summary>The hash of the frame's wire layout.</summary>
        public ulong LayoutHash { get; }

        /// <summary>The frame's <see cref="GeneratorTypes.CanonicalName"/>.</summary>
        public string CanonicalName => Namespace + "." + Controls + "." + Frame;
        public string CodeName => "global::" + CanonicalName;
    }
}
