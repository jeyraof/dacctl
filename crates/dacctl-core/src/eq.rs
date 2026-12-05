//! Parametric EQ shared by every device that has one: types, limits and filter maths.
//!
//! Only peaking filters exist so far. Add filter types when a device needs them.

use std::f64::consts::PI;

/// One EQ band (a peaking filter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    pub freq_hz: f64,
    pub q: f64,
    pub gain_db: f64,
}

/// A whole EQ setting: every band plus the gain applied before them.
#[derive(Debug, Clone, PartialEq)]
pub struct Eq {
    pub preamp_db: f64,
    pub bands: Vec<EqBand>,
    /// Preset number stored with the EQ, for devices that keep one, so apps can tell which preset is
    /// selected. Read from the device; on write, `None` lets the driver choose.
    pub preset: Option<u8>,
}

impl Eq {
    /// The same values with no preset number.
    pub fn clone_without_preset(&self) -> Eq {
        Eq { preset: None, ..self.clone() }
    }

    /// Same preamp and bands, ignoring the preset number.
    pub fn same_values(&self, other: &Eq) -> bool {
        self.preamp_db == other.preamp_db && self.bands == other.bands
    }
}

/// Allowed values and the device's resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub min: f64,
    pub max: f64,
    /// Smallest step the device stores. Values are rounded to it.
    pub step: f64,
}

impl Limits {
    pub fn contains(&self, value: f64) -> bool {
        value.is_finite() && value >= self.min && value <= self.max
    }
}

/// A named EQ setting that ships with the device's official app.
#[derive(Debug)]
pub struct EqPreset {
    /// Stable key for i18n lookups.
    pub key: &'static str,
    /// Name as the official app shows it.
    pub name: &'static str,
    /// Number the device stores with the bands, so the official app recognises the preset.
    pub device_index: u8,
    pub preamp_db: f64,
    pub bands: &'static [EqBand],
}

impl EqPreset {
    pub fn eq(&self) -> Eq {
        Eq { preamp_db: self.preamp_db, bands: self.bands.to_vec(), preset: Some(self.device_index) }
    }
}

/// What a device's EQ accepts.
#[derive(Debug)]
pub struct EqSpec {
    pub bands: usize,
    pub freq_hz: Limits,
    pub gain_db: Limits,
    pub q: Limits,
    pub preamp_db: Limits,
    /// Sample rate the device's filter coefficients are computed for.
    pub sample_rate_hz: f64,
    /// The device's flat setting.
    pub default_bands: &'static [EqBand],
    /// Official presets, in the order the official app lists them.
    pub presets: &'static [EqPreset],
}

impl EqSpec {
    /// Checks band count and ranges. Returns a message for the user when something is off.
    pub fn validate(&self, eq: &Eq) -> Result<(), String> {
        if eq.bands.len() != self.bands {
            return Err(format!("expected {} bands, got {}", self.bands, eq.bands.len()));
        }
        if !self.preamp_db.contains(eq.preamp_db) {
            return Err(format!("preamp must be {} to {} dB", self.preamp_db.min, self.preamp_db.max));
        }
        for (i, band) in eq.bands.iter().enumerate() {
            let n = i + 1;
            if !self.freq_hz.contains(band.freq_hz) {
                return Err(format!("band {n}: frequency must be {} to {} Hz", self.freq_hz.min, self.freq_hz.max));
            }
            if !self.gain_db.contains(band.gain_db) {
                return Err(format!("band {n}: gain must be {} to {} dB", self.gain_db.min, self.gain_db.max));
            }
            if !self.q.contains(band.q) {
                return Err(format!("band {n}: Q must be {} to {}", self.q.min, self.q.max));
            }
        }
        Ok(())
    }

    /// Rounds every value to the device's resolution.
    pub fn quantize(&self, eq: &Eq) -> Eq {
        let snap = |v: f64, l: Limits| if l.step > 0.0 { (v / l.step).round() * l.step } else { v };
        Eq {
            preset: eq.preset,
            preamp_db: snap(eq.preamp_db, self.preamp_db),
            bands: eq
                .bands
                .iter()
                .map(|b| EqBand {
                    freq_hz: snap(b.freq_hz, self.freq_hz),
                    q: snap(b.q, self.q),
                    gain_db: snap(b.gain_db, self.gain_db),
                })
                .collect(),
        }
    }

    pub fn default_eq(&self) -> Eq {
        Eq { preamp_db: 0.0, bands: self.default_bands.to_vec(), preset: None }
    }

    /// The official preset whose values equal `eq` after rounding to the device's resolution.
    /// The preset number is not compared.
    pub fn matching_preset(&self, eq: &Eq) -> Option<&'static EqPreset> {
        let eq = self.quantize(eq);
        self.presets.iter().find(|p| self.quantize(&p.eq()).same_values(&eq))
    }

    /// The official preset stored under `number`.
    pub fn preset_by_number(&self, number: u8) -> Option<&'static EqPreset> {
        self.presets.iter().find(|p| p.device_index == number)
    }
}

/// Second-order IIR filter with `a0` normalised to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Biquad {
    pub b: [f64; 3],
    /// `[1, a1, a2]`.
    pub a: [f64; 3],
}

impl Biquad {
    /// Peaking EQ from the Audio EQ Cookbook (R. Bristow-Johnson).
    pub fn peaking(band: &EqBand, sample_rate_hz: f64) -> Biquad {
        let a = 10f64.powf(band.gain_db / 40.0);
        let w = 2.0 * PI * band.freq_hz / sample_rate_hz;
        let alpha = w.sin() / (2.0 * band.q);
        let a0 = 1.0 + alpha / a;
        Biquad {
            b: [(1.0 + alpha * a) / a0, -2.0 * w.cos() / a0, (1.0 - alpha * a) / a0],
            a: [1.0, -2.0 * w.cos() / a0, (1.0 - alpha / a) / a0],
        }
    }

    /// Gain in dB at `freq_hz`.
    pub fn magnitude_db(&self, freq_hz: f64, sample_rate_hz: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sample_rate_hz;
        let eval = |c: &[f64; 3]| {
            let re = c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos();
            let im = -(c[1] * w.sin() + c[2] * (2.0 * w).sin());
            re * re + im * im
        };
        10.0 * (eval(&self.b) / eval(&self.a)).log10()
    }
}

/// Total response in dB (preamp plus every band) at each frequency.
pub fn response_db(eq: &Eq, sample_rate_hz: f64, freqs_hz: &[f64]) -> Vec<f64> {
    let filters: Vec<Biquad> = eq.bands.iter().map(|b| Biquad::peaking(b, sample_rate_hz)).collect();
    freqs_hz
        .iter()
        .map(|&f| eq.preamp_db + filters.iter().map(|q| q.magnitude_db(f, sample_rate_hz)).sum::<f64>())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 96_000.0;

    fn band(freq_hz: f64, q: f64, gain_db: f64) -> EqBand {
        EqBand { freq_hz, q, gain_db }
    }

    #[test]
    fn peaking_hits_its_gain_at_the_centre() {
        let f = Biquad::peaking(&band(1000.0, 1.0, 6.0), FS);
        assert!((f.magnitude_db(1000.0, FS) - 6.0).abs() < 1e-9);
        assert!(f.magnitude_db(20.0, FS).abs() < 0.05);
    }

    #[test]
    fn flat_band_is_transparent() {
        let f = Biquad::peaking(&band(20.0, 0.75, 0.0), FS);
        assert_eq!(f.b[0], 1.0);
        assert!((f.b[1] - f.a[1]).abs() < 1e-15 && (f.b[2] - f.a[2]).abs() < 1e-15);
        let eq = Eq { preamp_db: -3.0, bands: vec![band(100.0, 1.0, 0.0)], preset: None };
        assert!(response_db(&eq, FS, &[50.0, 5000.0]).iter().all(|db| (db + 3.0).abs() < 1e-9));
    }

    #[test]
    fn validate_reports_the_offending_band() {
        let spec = EqSpec {
            bands: 2,
            freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
            gain_db: Limits { min: -12.0, max: 12.0, step: 1.0 / 256.0 },
            q: Limits { min: 0.2, max: 12.0, step: 1.0 / 256.0 },
            preamp_db: Limits { min: -12.0, max: 0.0, step: 1.0 },
            sample_rate_hz: FS,
            default_bands: &[],
            presets: &[],
        };
        let ok = Eq { preamp_db: 0.0, bands: vec![band(100.0, 1.0, 0.0), band(1000.0, 1.0, 3.0)], preset: None };
        assert_eq!(spec.validate(&ok), Ok(()));
        let mut bad = ok.clone();
        bad.bands[1].gain_db = 13.0;
        assert_eq!(spec.validate(&bad), Err("band 2: gain must be -12 to 12 dB".into()));
        bad.bands[1].gain_db = f64::NAN;
        assert!(spec.validate(&bad).is_err());
        assert!(spec.validate(&Eq { preamp_db: 1.0, ..ok.clone() }).is_err());
        assert!(spec.validate(&Eq { preamp_db: 0.0, bands: vec![], preset: None }).is_err());

        let q = spec.quantize(&Eq { preamp_db: -2.4, bands: vec![band(99.6, 0.7501, 1.0001)], preset: Some(3) });
        assert_eq!(q.preset, Some(3));
        assert_eq!(q.preamp_db, -2.0);
        assert_eq!(q.bands[0], band(100.0, 192.0 / 256.0, 1.0));
    }
}
