use super::SelectionMode;

pub(super) struct Random(u64);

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
pub(super) struct SelectionState {
    next: usize,
    last: Option<usize>,
    shuffle: Vec<usize>,
    count: usize,
}

impl SelectionState {
    pub fn choose(&mut self, mode: SelectionMode, count: usize, random: &mut Random) -> usize {
        assert!(count != 0, "validated instrument has at least one clip");
        if self.count != count {
            self.shuffle.clear();
            self.next = 0;
            self.last = None;
            self.count = count;
        }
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
                if self.shuffle.is_empty() {
                    self.shuffle.extend(0..count);
                    for index in (1..count).rev() {
                        self.shuffle.swap(index, random.index(index + 1));
                    }
                }
                self.shuffle.pop().expect("refilled shuffle bag")
            }
        };
        self.last = Some(selected);
        selected
    }
}
