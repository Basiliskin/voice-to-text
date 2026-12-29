use crate::Config;
use std::fmt;

/// What the Mac can spare at this moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Conditions {
    pub free_memory_gb: f64,
    /// `None` while plugged in.
    pub battery_percent: Option<u8>,
}

/// Why processing should not start by itself now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Obstacle {
    Battery { percent: u8 },
    Memory { free_gb: f64 },
}

impl Conditions {
    pub fn obstacle(&self, config: &Config) -> Option<Obstacle> {
        self.low_battery(config).or_else(|| {
            let free_gb = self.free_memory_gb;
            (free_gb < config.min_free_memory_gb).then_some(Obstacle::Memory { free_gb })
        })
    }

    /// The only obstacle that also counts while processing runs: the models themselves use the memory.
    pub fn low_battery(&self, config: &Config) -> Option<Obstacle> {
        let percent = self.battery_percent.filter(|&percent| percent < config.min_battery_percent)?;
        Some(Obstacle::Battery { percent })
    }
}

impl fmt::Display for Obstacle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Battery { percent } => write!(f, "battery at {percent}%"),
            Self::Memory { free_gb } => write!(f, "only {free_gb:.1} GB of memory free"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_power_and_memory() {
        let config = Config { min_battery_percent: 30, min_free_memory_gb: 6.0, ..Config::default() };
        let obstacle = |free_memory_gb, battery_percent| {
            Conditions { free_memory_gb, battery_percent }.obstacle(&config).map(|o| o.to_string())
        };
        assert_eq!(obstacle(6.0, None), None);
        assert_eq!(obstacle(6.0, Some(30)), None);
        assert_eq!(obstacle(6.0, Some(29)).unwrap(), "battery at 29%");
        assert_eq!(obstacle(3.12, None).unwrap(), "only 3.1 GB of memory free");
        assert_eq!(Conditions { free_memory_gb: 1.0, battery_percent: None }.low_battery(&config), None);
    }
}
