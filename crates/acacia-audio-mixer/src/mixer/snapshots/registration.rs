use super::*;

impl Snapshots {
    pub fn register(&mut self, data: &SnapshotData) -> Result<(), AudioError> {
        let memory = &self.memory;
        match self
            .definitions
            .binary_search_by(|entry| entry.name.as_str().cmp(&data.name))
        {
            Ok(index) => self.definitions[index] = Definition::new(data, memory)?,
            Err(index) => self
                .definitions
                .try_insert_with(index, memory, || Definition::new(data, memory))?,
        }
        Ok(())
    }

    pub fn definition(&self, name: &str) -> Option<&SnapshotData> {
        self.definitions
            .iter()
            .find(|data| data.name == name)
            .map(|data| &***data)
    }

    pub fn is_active(&self, name: &str, sample: u64) -> bool {
        self.active
            .iter()
            .find(|active| active.data.name == name)
            .is_some_and(|active| active.audible(sample))
    }

    pub fn activate(
        &mut self,
        name: &str,
        sample: u64,
        rate: u32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let data = self
            .definitions
            .iter()
            .find(|data| data.name == name)
            .cloned()
            .ok_or_else(|| AudioError::InvalidEvent(format!("unknown snapshot '{name}'")))?;
        self.activate_data(data, None, sample.into(), rate, 1.0, fade)
    }

    pub fn acquire(
        &mut self,
        data: Arc<SnapshotData>,
        owner: acacia_audio_core::AudioEventId,
        start_at: acacia_audio_clock::ScheduledTime,
        rate: u32,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let prepared = self
            .active
            .iter()
            .map(|active| &active.data)
            .chain(self.definitions.iter())
            .find(|definition| definition.matches(&data))
            .cloned();
        let data = match prepared {
            Some(data) => data,
            None => Definition::new(&data, &self.memory)?,
        };
        self.activate_data(data, Some(owner), start_at, rate, intensity, fade)
    }

    fn activate_data(
        &mut self,
        data: Arc<Definition>,
        owner: Option<acacia_audio_core::AudioEventId>,
        start_at: acacia_audio_clock::ScheduledTime,
        rate: u32,
        intensity: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let order = self.next_order.saturating_add(1);
        let memory = &self.memory;
        match self
            .active
            .binary_search_by(|active| active.data.name.as_str().cmp(&data.name))
        {
            Ok(index) => {
                let active = &mut self.active[index];
                if !active.data.matches(&data)
                    && (!active.owners.is_empty() || (owner.is_some() && active.manual.is_some()))
                {
                    return Err(AudioError::InvalidEvent(
                        "snapshot definition differs from the active mix".into(),
                    ));
                }
                active.acquire(owner, start_at, rate, intensity, fade, memory)?;
                active.data = data;
                if owner.is_none() {
                    active.order = order;
                }
            }
            Err(index) => self.active.try_insert_with(index, memory, || {
                let mut active = SnapshotActivation {
                    data,
                    manual: None,
                    owners: DspVec::default(),
                    order,
                };
                active.acquire(owner, start_at, rate, intensity, fade, memory)?;
                Ok(active)
            })?,
        }
        self.next_order = order;
        Ok(())
    }
}

impl SnapshotActivation {
    fn acquire(
        &mut self,
        owner: Option<acacia_audio_core::AudioEventId>,
        start_at: acacia_audio_clock::ScheduledTime,
        rate: u32,
        intensity: f32,
        fade: Fade,
        memory: &AudioMemory,
    ) -> Result<(), AudioError> {
        let sample = start_at.dsp_sample();
        if let Some(owner) = owner {
            match self.owners.binary_search_by_key(&owner, |(id, _)| *id) {
                Ok(index) => {
                    let claim = &mut self.owners[index].1;
                    *claim = SnapshotClaim::new(
                        claim.ramp.weight_at(sample),
                        intensity,
                        start_at,
                        rate,
                        fade,
                    );
                }
                Err(index) => self.owners.try_insert_with(index, memory, || {
                    Ok((
                        owner,
                        SnapshotClaim::new(0.0, intensity, start_at, rate, fade),
                    ))
                })?,
            }
        } else {
            let from = self
                .manual
                .as_ref()
                .map_or(0.0, |claim| claim.ramp.weight_at(sample));
            self.manual = Some(SnapshotClaim::new(from, 1.0, start_at, rate, fade));
        }
        Ok(())
    }
}
