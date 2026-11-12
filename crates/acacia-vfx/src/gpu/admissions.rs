/// A conservative live population, independent of delayed particle statistics.
/// Admissions remain charged until a readback covers them or enough device
/// simulation has executed for their maximum lifetime to pass.
#[derive(Debug, Default)]
pub(crate) struct Admissions {
    batches: Vec<Admission>,
}

#[derive(Debug)]
struct Admission {
    frame: u64,
    count: u32,
    age: f32,
    lifetime: f32,
}

impl Admissions {
    pub(crate) fn count(&self) -> u32 {
        self.batches
            .iter()
            .fold(0u32, |sum, batch| sum.saturating_add(batch.count))
    }

    pub(crate) fn clear(&mut self) {
        self.batches.clear();
    }

    pub(crate) fn cancel(&mut self, frame: u64) {
        self.batches.retain(|batch| batch.frame != frame);
    }

    pub(crate) fn admit(&mut self, frame: u64, count: u32, lifetime: f32) {
        if count == 0 {
            return;
        }
        if let Some(batch) = self.batches.last_mut().filter(|batch| batch.frame == frame) {
            batch.count = batch.count.saturating_add(count);
            batch.lifetime = batch.lifetime.max(lifetime);
        } else {
            self.batches.push(Admission {
                frame,
                count,
                age: 0.0,
                lifetime,
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reconcile(&mut self, frame: u64, count: u32, lifetime: f32) {
        self.batches.retain(|batch| batch.frame > frame);
        // Starting at age zero on receipt is conservative even for a delayed
        // sample. Later admissions must remain charged in addition to it.
        self.admit(frame, count, lifetime);
    }

    pub(crate) fn advance(&mut self, frame: u64, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.batches.retain_mut(|batch| {
            // A frame can spawn at its last substep. Start aging its admissions
            // on the next executed frame, never on the CPU's planning clock.
            if batch.frame < frame {
                batch.age += dt;
                batch.age < batch.lifetime
            } else {
                true
            }
        });
    }
}

#[cfg(test)]
#[path = "../tests/gpu/admissions.rs"]
mod tests;
