using Xunit;

namespace Acacia.Engine.Tests;

public sealed class LifecycleAmbientStateTests
{
    [Fact]
    public void LifecycleAmbientStateIsIsolatedPerWorkerThread()
    {
        Phase originalPhase = Acacia.CurrentPhase;
        float originalDelta = Time.DeltaTime;
        float originalFixedDelta = Time.FixedDeltaTime;
        try
        {
            Acacia.CurrentPhase = Phase.FixedUpdate;
            Time.DeltaTime = 0.25f;
            Time.FixedDeltaTime = 0.5f;

            Phase workerInitialPhase = Phase.LateUpdate;
            float workerInitialDelta = -1f;
            float workerInitialFixedDelta = -1f;
            Exception? workerFailure = null;
            var worker = new Thread(() =>
            {
                try
                {
                    workerInitialPhase = Acacia.CurrentPhase;
                    workerInitialDelta = Time.DeltaTime;
                    workerInitialFixedDelta = Time.FixedDeltaTime;
                    Acacia.CurrentPhase = Phase.LateUpdate;
                    Time.DeltaTime = 9f;
                    Time.FixedDeltaTime = 1f / 30f;
                }
                catch (Exception error)
                {
                    workerFailure = error;
                }
            });
            worker.Start();
            worker.Join();

            Assert.Null(workerFailure);
            Assert.Equal(Phase.Update, workerInitialPhase);
            Assert.Equal(0f, workerInitialDelta);
            Assert.Equal(1f / 60f, workerInitialFixedDelta);
            Assert.Equal(Phase.FixedUpdate, Acacia.CurrentPhase);
            Assert.Equal(0.25f, Time.DeltaTime);
            Assert.Equal(0.5f, Time.FixedDeltaTime);
        }
        finally
        {
            Acacia.CurrentPhase = originalPhase;
            Time.DeltaTime = originalDelta;
            Time.FixedDeltaTime = originalFixedDelta;
        }
    }
}
