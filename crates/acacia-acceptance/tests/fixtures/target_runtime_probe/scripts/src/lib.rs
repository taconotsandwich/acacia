use acacia_script_rs::{script, ScriptCtx, Update};

/// Counts the frames its node has updated.
#[script]
#[derive(Clone, Default)]
struct FrameCounter {
    frames: u64,
}

impl Update for FrameCounter {
    fn update(&mut self, _: &mut ScriptCtx<'_>) {
        self.frames += 1;
    }
}

#[cfg(feature = "acacia-tests")]
mod tests {
    use super::*;
    use acacia_ecs::{ActivityPolicyKind, Disabled};
    use acacia_test::native::{ScriptTest, TestContext, TestStep};
    use acacia_test::{acacia_test, TestFailure, TestHost};
    use serde::Serialize;

    // Scripts cannot read the loaded world's name, so the probe reports the
    // world it was written for.
    const WORLD_NAME: &str = "main";
    const ROOT_NAME: &str = "TargetRuntimeProbe";
    const OBSERVED_FRAME: u64 = 3;

    #[derive(Serialize)]
    struct World {
        world_name: &'static str,
        roots: Vec<Root>,
    }

    #[derive(Serialize)]
    struct Root {
        name: &'static str,
        enabled: bool,
        semantic_counter: u64,
    }

    /// Records the probe root as the `target-runtime-world` observation at
    /// frame 3.
    #[acacia_test(host = TestHost::Player)]
    #[derive(Default)]
    struct TargetRuntimeProbeCase;

    impl ScriptTest for TargetRuntimeProbeCase {
        fn resume(
            &mut self,
            cx: &mut ScriptCtx<'_>,
            test: &mut TestContext,
        ) -> Result<TestStep, TestFailure> {
            if test.frame() < OBSERVED_FRAME {
                return Ok(TestStep::WaitFrames(OBSERVED_FRAME - test.frame()));
            }
            let roots = cx
                .find_node(ROOT_NAME, ActivityPolicyKind::IncludeInactive)
                .filter(|&node| cx.parent(node).is_none())
                .map(|node| Root {
                    name: ROOT_NAME,
                    enabled: cx.get_on::<Disabled>(node).is_none(),
                    semantic_counter: cx
                        .get_on::<FrameCounter>(node)
                        .map_or(0, |counter| counter.frames),
                })
                .into_iter()
                .collect();
            test.observe(
                "target-runtime-world",
                World {
                    world_name: WORLD_NAME,
                    roots,
                },
            )?;
            Ok(TestStep::Complete)
        }
    }
}
