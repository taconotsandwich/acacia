using System.Threading.Tasks;
using Acacia.Engine;
using Engine = Acacia.Engine.Acacia;

namespace ScriptTestAssembly;

/// <summary>Loops on <c>EndOfFrame</c> and <c>NextFixedUpdate</c>, to place each resume in its frame or step.</summary>
public partial class FrameWaitScript : AcaciaScript, IAwake, IUpdate, IFixedUpdate, ILateUpdate
{
    public int LateUpdateCount;
    public int FixedUpdateCount;
    public int EndOfFrameCount;
    public int FixedResumeCount;
    public int EarlyEndOfFrames;
    public int LateFixedResumes;
    private long _fixedUpdateTick = -1;

    public void Awake()
    {
        _ = CountEndsOfFrame();
        _ = CountFixedSteps();
    }

    // The last script callback before the frame's end is then never a fixed update.
    public void Update() { }

    public void LateUpdate() => LateUpdateCount++;

    public void FixedUpdate()
    {
        FixedUpdateCount++;
        _fixedUpdateTick = (long)Time.FixedTickCount;
    }

    private async Task CountEndsOfFrame()
    {
        while (true)
        {
            await Engine.EndOfFrame();
            OnEndOfFrame();
        }
    }

    private async Task CountFixedSteps()
    {
        while (true)
        {
            await Engine.NextFixedUpdate();
            OnFixedStep();
        }
    }

    private void OnEndOfFrame()
    {
        EndOfFrameCount++;
        // The frame's late update has run by its end.
        if (LateUpdateCount < EndOfFrameCount)
            EarlyEndOfFrames++;
    }

    private void OnFixedStep()
    {
        FixedResumeCount++;
        // The wait ends before the step's own fixed update.
        if (_fixedUpdateTick == (long)Time.FixedTickCount)
            LateFixedResumes++;
    }
}
