//! Parametric EQ shared by every device that has one: types, limits and filter maths.

use std::f64::consts::PI;

/// Shape of one EQ band. Devices list the ones they accept in [`EqSpec::filter_types`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilterType {
    #[default]
    Peaking,
    LowShelf,
    HighShelf,
    BandPass,
    LowPass,
    HighPass,
    AllPass,
}

impl FilterType {
    pub const ALL: [FilterType; 7] = [
        FilterType::Peaking,
        FilterType::LowShelf,
        FilterType::HighShelf,
        FilterType::BandPass,
        FilterType::LowPass,
        FilterType::HighPass,
        FilterType::AllPass,
    ];

    /// Stable string key for serialization.
    pub const fn key(self) -> &'static str {
        match self {
            FilterType::Peaking => "peaking",
            FilterType::LowShelf => "low_shelf",
            FilterType::HighShelf => "high_shelf",
            FilterType::BandPass => "band_pass",
            FilterType::LowPass => "low_pass",
            FilterType::HighPass => "high_pass",
            FilterType::AllPass => "all_pass",
        }
    }

    pub fn from_key(key: &str) -> Option<FilterType> {
        FilterType::ALL.into_iter().find(|t| t.key() == key)
    }

    /// Whether the band's gain shapes this filter. Pass filters ignore it.
    pub const fn uses_gain(self) -> bool {
        matches!(self, FilterType::Peaking | FilterType::LowShelf | FilterType::HighShelf)
    }
}

/// One EQ band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    pub freq_hz: f64,
    pub q: f64,
    pub gain_db: f64,
    pub filter: FilterType,
}

impl EqBand {
    /// A peaking band.
    pub const fn peaking(freq_hz: f64, q: f64, gain_db: f64) -> EqBand {
        EqBand { freq_hz, q, gain_db, filter: FilterType::Peaking }
    }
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

/// For devices that keep numbered EQ presets themselves and switch between them with the
/// `eq_preset` setting (FiiO). The EQ read from the device is the selected preset's.
///
/// Some devices cannot report the values of their built-in presets. Their [`crate::Driver::eq`] is
/// `None` while such a preset is selected or the EQ is off, and the driver reports every change of
/// that with [`crate::Update::Eq`], so that a UI can tell "nothing to read" from "not read yet".
#[derive(Debug)]
pub struct DevicePresets {
    /// Preset numbers whose bands and global gain can be changed. The others are read-only.
    pub editable: &'static [u8],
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
    /// Official presets, in the order the official app lists them, for devices whose presets live in
    /// the app. Empty when the device keeps them ([`EqSpec::device_presets`]).
    pub presets: &'static [EqPreset],
    /// Filter shapes the device accepts.
    pub filter_types: &'static [FilterType],
    /// Set when the device keeps its own presets. [`crate::Driver::set_eq`] then writes into the
    /// selected preset.
    pub device_presets: Option<DevicePresets>,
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
            if !self.filter_types.contains(&band.filter) {
                return Err(format!("band {n}: this device has no {} filter", band.filter.key().replace('_', " ")));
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
                    filter: b.filter,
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

    /// The band's filter from the Audio EQ Cookbook, with Q as the cookbook's Q for every shape.
    /// Devices that compute their own coefficients may differ; this is for drawing.
    pub fn new(band: &EqBand, sample_rate_hz: f64) -> Biquad {
        let w = 2.0 * PI * band.freq_hz / sample_rate_hz;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * band.q);
        let a = 10f64.powf(band.gain_db / 40.0);
        let shelf = 2.0 * a.sqrt() * alpha;
        let (b, a) = match band.filter {
            FilterType::Peaking => return Biquad::peaking(band, sample_rate_hz),
            FilterType::LowShelf => (
                [
                    a * ((a + 1.0) - (a - 1.0) * cos + shelf),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - shelf),
                ],
                [
                    (a + 1.0) + (a - 1.0) * cos + shelf,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - shelf,
                ],
            ),
            FilterType::HighShelf => (
                [
                    a * ((a + 1.0) + (a - 1.0) * cos + shelf),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - shelf),
                ],
                [
                    (a + 1.0) - (a - 1.0) * cos + shelf,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - shelf,
                ],
            ),
            FilterType::LowPass => {
                ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            FilterType::HighPass => {
                ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            FilterType::BandPass => ([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            FilterType::AllPass => ([1.0 - alpha, -2.0 * cos, 1.0 + alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
        };
        let a0 = a[0];
        Biquad { b: [b[0] / a0, b[1] / a0, b[2] / a0], a: [1.0, a[1] / a0, a[2] / a0] }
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
    let filters: Vec<Biquad> = eq.bands.iter().map(|b| Biquad::new(b, sample_rate_hz)).collect();
    freqs_hz
        .iter()
        .map(|&f| eq.preamp_db + filters.iter().map(|q| q.magnitude_db(f, sample_rate_hz)).sum::<f64>())
        .collect()
}

// TOPPING PEQ: what an EQ editor needs beyond one channel of bands, for devices whose official editor keeps the left
// and right channels apart, switches each band on and off and writes as the user edits (TOPPING,
// docs/protocols/topping/hid.md "PEQ 편집기"). [`Eq`] and [`EqBand`] stay as they are: every other device is one
// channel with every band on, and [`StereoEq::linked`] makes one of those into this shape.

/// Which channels an edit covers on a device that keeps its left and right channels apart ([`StereoEq`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EqChannel {
    /// Both channels alike: the official editor's L+R.
    #[default]
    Both,
    Left,
    Right,
}

impl EqChannel {
    pub const ALL: [EqChannel; 3] = [EqChannel::Both, EqChannel::Left, EqChannel::Right];

    /// Stable string key for serialization.
    pub const fn key(self) -> &'static str {
        match self {
            EqChannel::Both => "both",
            EqChannel::Left => "left",
            EqChannel::Right => "right",
        }
    }

    pub fn from_key(key: &str) -> Option<EqChannel> {
        EqChannel::ALL.into_iter().find(|c| c.key() == key)
    }

    pub const fn covers_left(self) -> bool {
        !matches!(self, EqChannel::Right)
    }

    pub const fn covers_right(self) -> bool {
        !matches!(self, EqChannel::Left)
    }
}

/// What an edit changes in one band. `None` leaves a value as it is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BandChange {
    pub filter: Option<FilterType>,
    pub freq_hz: Option<f64>,
    pub gain_db: Option<f64>,
    pub q: Option<f64>,
    /// The band's on/off switch ([`EqEditing::band_switches`]).
    pub on: Option<bool>,
}

impl BandChange {
    /// Whether it changes a value of the band, not only its switch.
    pub fn changes_values(&self) -> bool {
        self.filter.is_some() || self.freq_hz.is_some() || self.gain_db.is_some() || self.q.is_some()
    }
}

/// One change made in an EQ editor that writes as the user edits ([`crate::Driver::live_eq`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EqEdit {
    /// Band `band` (from 0) of the channels `channel` covers.
    Band { channel: EqChannel, band: usize, change: BandChange },
    /// The preamp (global gain) of the channels `channel` covers.
    Preamp { channel: EqChannel, db: f64 },
}

/// An EQ whose left and right channels a device keeps apart, with an on/off switch for each band (TOPPING PEQ). A band
/// that is off leaves the sound alone whatever its values. `left.preset` is the preset's number.
#[derive(Debug, Clone, PartialEq)]
pub struct StereoEq {
    pub left: Eq,
    pub right: Eq,
    /// Which bands of each channel are on, one per band.
    pub left_on: Vec<bool>,
    pub right_on: Vec<bool>,
    /// The device's channel mode for this preset: the channels are edited apart (the official editor's L/R) rather
    /// than as one (L+R).
    pub separate: bool,
}

impl StereoEq {
    /// Both channels `eq`, every band on, edited as one.
    pub fn linked(eq: &Eq) -> StereoEq {
        StereoEq {
            left: eq.clone(),
            right: eq.clone(),
            left_on: vec![true; eq.bands.len()],
            right_on: vec![true; eq.bands.len()],
            separate: false,
        }
    }

    /// The channel an editor shows for `channel`: the left one for both.
    pub fn channel(&self, channel: EqChannel) -> (&Eq, &[bool]) {
        match channel {
            EqChannel::Right => (&self.right, &self.right_on),
            _ => (&self.left, &self.left_on),
        }
    }

    /// The channel as it sounds, for drawing: bands that are off are flat (peaking, 0 dB).
    pub fn audible(&self, channel: EqChannel) -> Eq {
        let (eq, on) = self.channel(channel);
        let bands = eq
            .bands
            .iter()
            .zip(on.iter().chain(std::iter::repeat(&true)))
            .map(|(b, &on)| if on { *b } else { EqBand { gain_db: 0.0, filter: FilterType::Peaking, ..*b } })
            .collect();
        Eq { bands, ..eq.clone() }
    }

    /// Whether the channels differ in their preamp or in any band (its switch, shape, frequency, gain or Q): what the
    /// official editor checks before it goes back to L+R (`tQ`, which then asks before copying the left channel over the
    /// right).
    pub fn channels_differ(&self) -> bool {
        self.left.preamp_db != self.right.preamp_db
            || self.left.bands != self.right.bands
            || self.left_on != self.right_on
    }

    /// Makes the right channel a copy of the left (the official editor going back to L+R after asking).
    pub fn link(&mut self) {
        self.right = Eq { preset: self.right.preset, ..self.left.clone() };
        self.right_on = self.left_on.clone();
        self.separate = false;
    }

    /// Applies an edit as the official editor does (`o1`, `cw`): a change of a band's values switches the band on unless
    /// the edit says otherwise, and an edit of both channels leaves the right channel a copy of the left (its bands and
    /// its preamp). Errors are messages for the user.
    pub fn apply(&mut self, edit: &EqEdit) -> Result<(), String> {
        match *edit {
            EqEdit::Preamp { channel, db } => {
                if channel.covers_left() {
                    self.left.preamp_db = db;
                }
                if channel.covers_right() {
                    self.right.preamp_db = db;
                }
            }
            EqEdit::Band { channel, band, change } => {
                let (eq, on) = match channel {
                    EqChannel::Right => (&mut self.right, &mut self.right_on),
                    _ => (&mut self.left, &mut self.left_on),
                };
                let (Some(b), Some(on)) = (eq.bands.get_mut(band), on.get_mut(band)) else {
                    return Err(format!("band {}: this EQ has {} bands", band + 1, eq.bands.len()));
                };
                if let Some(filter) = change.filter {
                    b.filter = filter;
                }
                if let Some(freq_hz) = change.freq_hz {
                    b.freq_hz = freq_hz;
                }
                if let Some(gain_db) = change.gain_db {
                    b.gain_db = gain_db;
                }
                if let Some(q) = change.q {
                    b.q = q;
                }
                *on = change.on.unwrap_or(*on || change.changes_values());
                if channel == EqChannel::Both {
                    let preset = self.right.preset;
                    self.right = Eq { preset, ..self.left.clone() };
                    self.right_on = self.left_on.clone();
                }
            }
        }
        Ok(())
    }
}

/// How a device writes as the user edits its EQ (TOPPING's official PEQ editor). The core owns no timers: the platform
/// keeps these, and asks the driver for each write ([`crate::Driver::live_eq`], [`crate::Driver::live_eq_refresh`],
/// [`crate::Driver::save_eq`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveEq {
    /// While a value is being dragged: one write at a time with the latest value, the next one no sooner than this
    /// after the last one started.
    pub drag_ms: u32,
    /// After a change: how long before the changes made go out together (once no drag or write is going on).
    pub settle_ms: u32,
    /// After the last change: when to store the whole preset ([`crate::Driver::save_eq`] without selecting it).
    pub save_ms: u32,
    /// After the last write of a value: when to send [`crate::Driver::live_eq_refresh`].
    pub refresh_ms: u32,
}

/// How a device's EQ editor works beyond [`EqSpec`] ([`crate::Driver::eq_editing`]). The default is the plain editor:
/// one channel, every band on, changes written with "Apply".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EqEditing {
    /// The preset's left and right channels can be edited apart (L+R / L / R): [`crate::Driver::stereo_eq`],
    /// [`crate::Driver::set_eq_separate`].
    pub channels: bool,
    /// Each band has an on/off switch ([`BandChange::on`]).
    pub band_switches: bool,
    /// Changes are written as the user makes them, with these timings, instead of with "Apply".
    pub live: Option<LiveEq>,
    /// Warn when the response (preamp and bands that are on) goes above 0 dB, as the official editor does.
    pub clipping_warning: bool,
    /// Choosing a preset (`eq_preset`) while the EQ is off turns it on, as the official selector does (TOPPING: "OFF,
    /// EQ1 …"), so an editor lets the user choose one then. Otherwise presets are chosen only with the EQ on.
    pub preset_turns_on: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 96_000.0;

    fn band(freq_hz: f64, q: f64, gain_db: f64) -> EqBand {
        EqBand::peaking(freq_hz, q, gain_db)
    }

    fn shaped(filter: FilterType, freq_hz: f64, q: f64, gain_db: f64) -> EqBand {
        EqBand { filter, ..band(freq_hz, q, gain_db) }
    }

    fn at(band: EqBand, freq_hz: f64) -> f64 {
        Biquad::new(&band, FS).magnitude_db(freq_hz, FS)
    }

    #[test]
    fn shelves_reach_their_gain_on_their_side() {
        let low = shaped(FilterType::LowShelf, 200.0, 0.71, 6.0);
        assert!((at(low, 20.0) - 6.0).abs() < 0.1 && at(low, 10_000.0).abs() < 0.1);
        let high = shaped(FilterType::HighShelf, 2000.0, 0.71, -6.0);
        assert!((at(high, 20_000.0) + 6.0).abs() < 0.2 && at(high, 50.0).abs() < 0.1);
    }

    #[test]
    fn pass_filters_ignore_gain() {
        let low_pass = shaped(FilterType::LowPass, 1000.0, 0.71, 6.0);
        assert!(at(low_pass, 50.0).abs() < 0.1 && at(low_pass, 10_000.0) < -30.0);
        let high_pass = shaped(FilterType::HighPass, 1000.0, 0.71, 6.0);
        assert!(at(high_pass, 20_000.0).abs() < 0.1 && at(high_pass, 100.0) < -30.0);
        let band_pass = shaped(FilterType::BandPass, 1000.0, 2.0, 6.0);
        assert!(at(band_pass, 1000.0).abs() < 1e-9 && at(band_pass, 100.0) < -20.0);
        let all_pass = shaped(FilterType::AllPass, 1000.0, 1.0, 6.0);
        assert!([50.0, 1000.0, 15_000.0].iter().all(|&f| at(all_pass, f).abs() < 1e-9));
    }

    #[test]
    fn filter_keys_round_trip() {
        for t in FilterType::ALL {
            assert_eq!(FilterType::from_key(t.key()), Some(t));
        }
        assert_eq!(FilterType::from_key("notch"), None);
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
            filter_types: &[FilterType::Peaking],
            device_presets: None,
        };
        let ok = Eq { preamp_db: 0.0, bands: vec![band(100.0, 1.0, 0.0), band(1000.0, 1.0, 3.0)], preset: None };
        assert_eq!(spec.validate(&ok), Ok(()));
        let mut bad = ok.clone();
        bad.bands[1].gain_db = 13.0;
        assert_eq!(spec.validate(&bad), Err("band 2: gain must be -12 to 12 dB".into()));
        bad.bands[1].gain_db = f64::NAN;
        assert!(spec.validate(&bad).is_err());
        let mut shelf = ok.clone();
        shelf.bands[0].filter = FilterType::LowShelf;
        assert_eq!(spec.validate(&shelf), Err("band 1: this device has no low shelf filter".into()));
        assert!(spec.validate(&Eq { preamp_db: 1.0, ..ok.clone() }).is_err());
        assert!(spec.validate(&Eq { preamp_db: 0.0, bands: vec![], preset: None }).is_err());

        let q = spec.quantize(&Eq { preamp_db: -2.4, bands: vec![band(99.6, 0.7501, 1.0001)], preset: Some(3) });
        assert_eq!(q.preset, Some(3));
        assert_eq!(q.preamp_db, -2.0);
        assert_eq!(q.bands[0], band(100.0, 192.0 / 256.0, 1.0));
    }

    // TOPPING PEQ

    fn stereo() -> StereoEq {
        let eq = Eq { preamp_db: -3.0, bands: vec![band(100.0, 1.0, 2.0), band(1000.0, 0.7, 0.0)], preset: Some(1) };
        StereoEq::linked(&eq)
    }

    fn gain(channel: EqChannel, band: usize, gain_db: f64) -> EqEdit {
        EqEdit::Band { channel, band, change: BandChange { gain_db: Some(gain_db), ..BandChange::default() } }
    }

    #[test]
    fn channel_keys_round_trip() {
        for c in EqChannel::ALL {
            assert_eq!(EqChannel::from_key(c.key()), Some(c));
        }
        assert_eq!(EqChannel::from_key("mid"), None);
        assert!(EqChannel::Both.covers_left() && EqChannel::Both.covers_right());
        assert!(!EqChannel::Left.covers_right() && !EqChannel::Right.covers_left());
    }

    #[test]
    fn edits_of_one_channel_leave_the_other_alone() {
        let mut s = stereo();
        s.left_on[1] = false;
        s.right_on[1] = false;
        s.apply(&gain(EqChannel::Right, 1, -4.0)).unwrap();
        // A value change switches its band on, as the official editor's does.
        assert_eq!((s.right.bands[1].gain_db, s.right_on[1]), (-4.0, true));
        assert_eq!((s.left.bands[1].gain_db, s.left_on[1]), (0.0, false));
        assert!(s.channels_differ());
        s.apply(&EqEdit::Preamp { channel: EqChannel::Left, db: 2.0 }).unwrap();
        assert_eq!((s.left.preamp_db, s.right.preamp_db), (2.0, -3.0));
        // An edit of both channels leaves the right one a copy of the left, preamp included.
        s.apply(&gain(EqChannel::Both, 0, 5.0)).unwrap();
        assert_eq!(s.right.bands, s.left.bands);
        assert_eq!((s.right.preamp_db, s.right.preset, s.right_on.clone()), (2.0, Some(1), s.left_on.clone()));
        assert!(!s.channels_differ());
        // A switch alone.
        let off = BandChange { on: Some(false), ..BandChange::default() };
        s.apply(&EqEdit::Band { channel: EqChannel::Left, band: 0, change: off }).unwrap();
        assert!(!s.left_on[0] && s.right_on[0]);
        assert!(s.apply(&gain(EqChannel::Left, 2, 1.0)).unwrap_err().contains("band 3"));
    }

    #[test]
    fn bands_that_are_off_draw_flat() {
        let mut s = stereo();
        s.left.bands[0].filter = FilterType::LowShelf;
        s.left_on[0] = false;
        let audible = s.audible(EqChannel::Left);
        assert_eq!(audible.bands[0], band(100.0, 1.0, 0.0));
        assert!(response_db(&audible, FS, &[50.0, 5000.0]).iter().all(|db| (db + 3.0).abs() < 1e-9));
        assert_eq!(s.audible(EqChannel::Right).bands[0], band(100.0, 1.0, 2.0));
        s.link();
        assert_eq!(s.audible(EqChannel::Right).bands[0], band(100.0, 1.0, 0.0));
    }
}
