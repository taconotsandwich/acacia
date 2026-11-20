use super::SelectionMode;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer, table::Table};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Default)]
pub struct Selections(Table<String, SelectionEntry>);

struct SelectionEntry {
    state: SelectionState,
    _name_storage: MemoryReservation,
}

impl Selections {
    pub fn prepare(
        &mut self,
        name: &str,
        mode: SelectionMode,
        count: usize,
        memory: &AudioMemory,
    ) -> Result<&mut SelectionState, AudioError> {
        if !self.0.contains_key(name) {
            let insertion = self.0.prepare_insert(name, memory)?;
            let storage = memory.reserve(AudioMemoryCategory::Dsp, name.len() as u64)?;
            let mut state = SelectionState::default();
            state.prepare(mode, count, memory)?;
            insertion.commit(std::iter::once((
                name.to_owned(),
                SelectionEntry {
                    state,
                    _name_storage: storage,
                },
            )));
        } else {
            self.0
                .get_mut(name)
                .expect("existing selection")
                .state
                .prepare(mode, count, memory)?;
        }
        Ok(&mut self.0.get_mut(name).expect("prepared selection").state)
    }
}

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1_u32 << 24) as f32
    }
    pub fn index(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

#[derive(Default)]
pub struct SelectionState {
    next: usize,
    last: Option<usize>,
    shuffle: DspBuffer<usize>,
    remaining: usize,
    count: usize,
}

impl SelectionState {
    test_access! {
        fn prepare(
            &mut self,
            mode: SelectionMode,
            count: usize,
            memory: &AudioMemory,
        ) -> Result<(), AudioError> {
            assert!(count != 0, "validated instrument has at least one clip");
            let shuffle = if matches!(mode, SelectionMode::Shuffle) && self.shuffle.len() != count {
                Some(DspBuffer::filled(count, 0, memory)?)
            } else {
                None
            };
            if self.count != count {
                self.shuffle = Default::default();
                self.remaining = 0;
                self.next = 0;
                self.last = None;
                self.count = count;
            }
            if let Some(shuffle) = shuffle {
                self.shuffle = shuffle;
                self.remaining = 0;
            }
            Ok(())
        }
    }

    pub fn choose(&mut self, mode: SelectionMode, count: usize, random: &mut Random) -> usize {
        assert_eq!(self.count, count, "prepared selection count");
        let selected = match mode {
            SelectionMode::Random => random.index(count),
            SelectionMode::Sequential => {
                let selected = self.next;
                self.next = (self.next + 1) % count;
                selected
            }
            SelectionMode::RandomNoRepeat if count > 1 && self.last.is_some() => {
                let selected = random.index(count - 1);
                selected + usize::from(selected >= self.last.unwrap())
            }
            SelectionMode::RandomNoRepeat => random.index(count),
            SelectionMode::Shuffle => {
                if self.remaining == 0 {
                    for (index, value) in self.shuffle.iter_mut().enumerate() {
                        *value = index;
                    }
                    for index in (1..count).rev() {
                        self.shuffle.swap(index, random.index(index + 1));
                    }
                    self.remaining = count;
                }
                self.remaining -= 1;
                self.shuffle[self.remaining]
            }
        };
        self.last = Some(selected);
        selected
    }
}

#[cfg(test)]
#[path = "../tests/event/selection.rs"]
pub(crate) mod tests;
