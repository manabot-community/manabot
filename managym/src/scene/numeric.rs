//! Apply the policy vocabulary’s numeric readings to packed node columns.

#[derive(Clone, Copy)]
pub enum ScalarReading {
    AsIs,
    Log,
    Rank,
    OneHot(usize),
    Steps(usize),
}

impl ScalarReading {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "as_is" => Self::AsIs,
            "log" => Self::Log,
            "rank" => Self::Rank,
            _ => {
                let (kind, size) = name.split_once(':')?;
                let size = size.parse().ok().filter(|n| (1..usize::MAX).contains(n))?;
                match kind {
                    "one_hot" => Self::OneHot(size),
                    "steps" => Self::Steps(size),
                    _ => return None,
                }
            }
        })
    }

    pub fn width(self) -> usize {
        match self {
            Self::OneHot(size) | Self::Steps(size) => size + 1,
            Self::Skip => 0,
            _ => 1,
        }
    }

    #[inline]
    pub fn write(self, value: f32, out: &mut [f32], scales: &ReadingScales) {
        match self {
            Self::AsIs => out[0] = value,
            Self::Log => out[0] = scales.log(f64::from(value)),
            Self::Rank => out[0] = value / scales.rank,
            Self::OneHot(size) => {
                let code = (value as usize).min(size + 1);
                if code > 0 {
                    out[code - 1] = 1.0;
                }
            }
            Self::Steps(size) => {
                out[0] = value;
                let count = ((f64::from(value) * 10.0).round_ties_even() as usize).min(size);
                out[1..1 + count].fill(1.0);
            }
        }
    }
}

pub struct ReadingScales {
    pub rank: f32,
    pub log_counts: Vec<f32>,
}

impl ReadingScales {
    #[inline]
    pub fn log(&self, value: f64) -> f32 {
        let magnitude = value.abs();
        let index = magnitude as usize;
        let log = match self.log_counts.get(index) {
            Some(&log) if index as f64 == magnitude => log,
            _ => (magnitude.ln_1p() / 10.0) as f32,
        };
        log.copysign(value as f32)
    }
}
