use std::{collections::VecDeque, fmt::Write};

const SAMPLES: usize = 201;
const TOP_RATE: f32 = 1100.0;

pub struct RateHistory(VecDeque<Option<f32>>);

impl Default for RateHistory {
    fn default() -> Self {
        RateHistory(VecDeque::from(vec![None; SAMPLES]))
    }
}

impl RateHistory {
    pub fn push(&mut self, rate: Option<f32>) {
        self.0.pop_front();
        self.0.push_back(rate);
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn rates(&self) -> impl Iterator<Item = Option<f32>> + '_ {
        self.0.iter().copied()
    }

    pub fn average(&self) -> Option<f32> {
        let measured: Vec<f32> = self.rates().flatten().collect();
        (!measured.is_empty()).then(|| measured.iter().sum::<f32>() / measured.len() as f32)
    }

    pub fn line(&self, width: f32, height: f32) -> String {
        let mut line = String::new();
        let mut drawing = false;
        for (i, rate) in self.rates().enumerate() {
            if let Some(rate) = rate {
                let x = width * i as f32 / (SAMPLES - 1) as f32;
                let y = height * (1.0 - (rate / TOP_RATE).min(1.0));
                if !drawing {
                    let _ = write!(line, "M {:.1} {y:.1} ", x - 1.0);
                }
                let _ = write!(line, "L {x:.1} {y:.1} ");
            }
            drawing = rate.is_some();
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_break_the_line() {
        let mut history = RateHistory::default();
        for rate in [Some(1000.0), Some(1000.0), None, Some(500.0)] {
            history.push(rate);
        }
        assert_eq!(history.line(100.0, 110.0).matches('M').count(), 2);
        assert!(history.line(100.0, 110.0).ends_with("L 100.0 60.0 "));
        assert_eq!(history.rates().count(), SAMPLES);
        assert!(!history.is_empty() && RateHistory::default().is_empty());
        assert!((history.average().unwrap() - 833.3).abs() < 0.1);
    }

    #[test]
    fn empty_history_draws_nothing() {
        assert_eq!(RateHistory::default().line(100.0, 100.0), "");
        assert_eq!(RateHistory::default().average(), None);
    }
}
