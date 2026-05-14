#[derive(Debug, Clone)]
pub struct AudioPcm {
    /// Mono samples, f32 in [-1.0, 1.0]
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl AudioPcm {
    pub fn duration_ms(&self) -> u32 {
        if self.sample_rate == 0 {
            return 0;
        }
        ((self.samples.len() as u64 * 1000) / self.sample_rate as u64) as u32
    }
}
