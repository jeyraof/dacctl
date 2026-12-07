//! iBasso HID64 protocol: DC04 Ultra, Macchiato and D18 over HID report `0x4B`.
//!
//! Spec: `docs/protocols/ibasso/hid64.md`, `dc04-ultra.md`, `macchiato.md`, `d18.md`. Everything here
//! follows the official iBasso UAC web app; none of it has been tried on a real device by dacctl.
//!
//! Every frame is a 63-byte output report `0x4B`, zero-padded, as the official app sends it.
//! Settings live in sections of up to five fields. A section is read with `80 3F 08 <cmd> <section>`
//! and written whole with `01 3F 08 <cmd> <section> <fields>`, so a write needs the section's current
//! values (read-modify-write). The device acknowledges a write with `00 3F 08 00 <section> <fields>`.
//! Writes wait for that acknowledgement and are resent without it (a DC04 Ultra is reported to drop
//! some writes). The acknowledgement only confirms the write and is not applied to the state: a late
//! one could roll back a newer write.
//!
//! The EQ index (filter section field 1) selects off, one of seven built-in presets whose bands cannot
//! be read, or one of three custom PEQ slots (device slots 7 to 9). Bands are read with
//! `80 09 1F <slot> <band>` and written with `01 09 1F …`, followed by "EQ done" (`01 0A 04`) and a save
//! to flash (`01 01 04`).

use crate::driver::{Driver, Error, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidId, Packet, ReplyMatch, Request};
use SettingId::{
    AmpMode, CoaxialOutput, DacGain, DeviceLanguage, DigitalFilter, Dre, Gain, MicInput, OpVoltage, ScreenRotation,
    ScreenTimeout, ThemeColor, ThemeMode,
};

use super::VENDOR_ID_HID64;

pub const REPORT_ID: u8 = 0x4B;
/// Output report payload size. The official app zero-pads every frame to it.
const REPORT_LEN: usize = 63;

// Byte 0 of a frame.
const QUERY: u8 = 0x80;
const WRITE: u8 = 0x01;
const ACK: u8 = 0x00;
// Bytes 1 and 2: command and its length byte.
const SECTION: [u8; 2] = [0x3F, 0x08];
const EQ_BAND: [u8; 2] = [0x09, 0x1F];
const EQ_DONE: [u8; 2] = [0x0A, 0x04];
const EQ_SAVE: [u8; 2] = [0x01, 0x04];

/// The official app waits this long for each reply and resends twice.
const REPLY_TIMEOUT_MS: u32 = 200;
const RETRIES: u8 = 2;
/// The official app waits this long after switching to a custom EQ slot before reading its bands.
const SLOT_SETTLE_MS: u32 = 150;

/// Most fields any section has.
const MAX_FIELDS: usize = 5;
/// Wire value of a centred channel balance.
const BALANCE_CENTRE: i32 = 10;
/// The OP voltage setting is in tenths of a volt; the device counts from 4.0 V.
const OP_VOLTAGE_BASE: i32 = 40;

const BANDS: usize = 10;
/// Device slot of Custom 1. Custom 2 and 3 follow.
const FIRST_SLOT: u8 = 7;
const SLOTS: usize = 3;
/// EQ index that turns the EQ off.
const EQ_OFF: u8 = 0;
/// EQ index of Custom 1, which the official app turns the EQ on with when it knows no other.
const CUSTOM_1: u8 = 8;
/// Built-in presets and custom slots: the EQ indexes `eq_preset` offers.
const EQ_INDEXES: std::ops::RangeInclusive<u8> = 1..=10;

/// The device slot an EQ index selects, for the custom slots (index 8 to 10 = slot 7 to 9).
fn custom_slot(index: u8) -> Option<u8> {
    (8..=10).contains(&index).then(|| index - 1)
}

/// JavaScript's `Math.round`: halves round up, also below zero.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `value` to two decimals, as the official app shows device values (`toFixed(2)`).
fn two_decimals(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    /// FPGA (firmware) version. Read only.
    Fpga,
    /// Volume, left and right.
    Volume,
    Filter,
    /// The official app calls it "SPDIF".
    Codec,
    Screen,
    Uac,
}

impl Section {
    /// In the official app's init order.
    const ALL: [Section; 6] =
        [Section::Fpga, Section::Volume, Section::Filter, Section::Codec, Section::Screen, Section::Uac];

    /// Byte 4 of every frame for the section.
    fn code(self) -> u8 {
        match self {
            Section::Fpga => 0xF0,
            Section::Volume => 0x10,
            Section::Filter => 0x20,
            Section::Codec => 0x30,
            Section::Screen => 0x40,
            Section::Uac => 0x50,
        }
    }

    fn from_code(code: u8) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.code() == code)
    }

    /// Byte 3 of the query (HID8 command ids: GET_FPGA_VERSION, GET_VOLUME_LEFT_2, GET_FILTER,
    /// GET_SPDIF, GET_VOLUME_KEY_CONTROL, GET_UAC).
    fn query_cmd(self) -> u8 {
        match self {
            Section::Fpga => 0x58,
            Section::Volume => 0x42,
            Section::Filter => 0x59,
            Section::Codec => 0x60,
            Section::Screen => 0x61,
            Section::Uac => 0x63,
        }
    }

    /// Byte 3 of a write (SET_VOLUME_LEFT_1, SET_DIGITAL_FILTER_1, SET_CODEC_EXTERNAL, SET_UAC).
    fn write_cmd(self) -> Option<u8> {
        match self {
            Section::Fpga => None,
            Section::Volume => Some(0x01),
            Section::Filter => Some(0x11),
            Section::Codec | Section::Screen => Some(0x19),
            Section::Uac => Some(0x21),
        }
    }

    /// Index into [`Hid64Driver::sections`], for the sections written field by field.
    fn fields_index(self) -> Option<usize> {
        match self {
            Section::Filter => Some(0),
            Section::Codec => Some(1),
            Section::Screen => Some(2),
            Section::Uac => Some(3),
            Section::Fpga | Section::Volume => None,
        }
    }
}

/// What one field of a section holds for a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    /// A setting. Wire value = setting value + offset.
    Setting(SettingId, i32),
    /// The EQ index: off, a built-in preset or a custom slot. Shown as `eq_enabled` and `eq_preset`.
    EqIndex,
    /// Not shown for the model: written back as the device reported it.
    Keep,
    /// Always written as `00`, as the official app does.
    Zero,
}

const fn setting(id: SettingId) -> Field {
    Field::Setting(id, 0)
}

/// A model's section layouts: what each field is. A write sends exactly these fields, then zeros.
#[derive(Debug)]
pub struct Profile {
    filter: &'static [Field],
    codec: &'static [Field],
    screen: &'static [Field],
    uac: &'static [Field],
}

impl Profile {
    fn fields(&self, section: Section) -> &'static [Field] {
        match section {
            Section::Filter => self.filter,
            Section::Codec => self.codec,
            Section::Screen => self.screen,
            Section::Uac => self.uac,
            Section::Fpga | Section::Volume => &[],
        }
    }

    /// The section and field index holding `field`.
    fn find(&self, field: impl Fn(Field) -> bool) -> Option<(Section, usize)> {
        [Section::Filter, Section::Codec, Section::Screen, Section::Uac]
            .into_iter()
            .find_map(|s| self.fields(s).iter().position(|&f| field(f)).map(|i| (s, i)))
    }

    /// Where a setting lives: section, field index and wire offset.
    fn locate(&self, id: SettingId) -> Option<(Section, usize, i32)> {
        let (section, index) = self.find(|f| matches!(f, Field::Setting(i, _) if i == id))?;
        match self.fields(section)[index] {
            Field::Setting(_, offset) => Some((section, index, offset)),
            _ => None,
        }
    }

    fn eq_index_field(&self) -> Option<usize> {
        self.find(|f| f == Field::EqIndex).map(|(_, i)| i)
    }
}

/// One EQ band as the device reports and stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawBand {
    pub freq_hz: u16,
    /// Q × 256.
    pub q: u16,
    /// dB × 256.
    pub gain: i16,
    pub filter_type: u8,
}

/// Filter type codes: `1` low shelf … `7` all pass. `0` ("disable" in the official app) is never offered.
const FILTER_CODES: [(u8, FilterType); 7] = [
    (1, FilterType::LowShelf),
    (2, FilterType::Peaking),
    (3, FilterType::HighShelf),
    (4, FilterType::LowPass),
    (5, FilterType::HighPass),
    (6, FilterType::BandPass),
    (7, FilterType::AllPass),
];

impl RawBand {
    /// The band as the official app reads it (Q and gain to two decimals), or `None` for an unknown
    /// filter type.
    fn band(self) -> Option<EqBand> {
        let filter = FILTER_CODES.iter().find(|(code, _)| *code == self.filter_type)?.1;
        Some(EqBand {
            freq_hz: f64::from(self.freq_hz),
            q: two_decimals(f64::from(self.q) / 256.0),
            gain_db: two_decimals(f64::from(self.gain) / 256.0),
            filter,
        })
    }

    /// The band as the official app writes it: frequency in whole Hz, Q to 0.01 and gain to 0.1 (its
    /// editor's steps), then Q and gain × 256, all rounded with `Math.round`. `band` must have passed
    /// [`EqSpec::validate`].
    fn from_band(band: &EqBand) -> Result<RawBand, Error> {
        let q = js_round(band.q * 100.0) / 100.0;
        let gain = js_round(band.gain_db * 10.0) / 10.0;
        let filter_type = FILTER_CODES.iter().find(|(_, t)| *t == band.filter).map(|(code, _)| *code);
        let out_of_range = || Error::InvalidEq("EQ value out of range".into());
        Ok(RawBand {
            freq_hz: u16::try_from(js_round(band.freq_hz) as i64).map_err(|_| out_of_range())?,
            q: u16::try_from(js_round(q * 256.0) as i64).map_err(|_| out_of_range())?,
            gain: i16::try_from(js_round(gain * 256.0) as i64).map_err(|_| out_of_range())?,
            filter_type: filter_type.ok_or_else(out_of_range)?,
        })
    }
}

fn packet(head: &[u8]) -> Packet {
    assert!(head.len() <= REPORT_LEN, "frame too long");
    let mut data = head.to_vec();
    data.resize(REPORT_LEN, 0);
    Packet::HidOutput { report_id: REPORT_ID, data }
}

/// A request that waits for a report `0x4B` with these bytes.
fn with_reply(head: &[u8], reply: Vec<(usize, u8)>, settle_ms: u32) -> Request {
    Request {
        packet: packet(head),
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes: reply }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: RETRIES,
        settle_ms,
    }
}

/// A frame the official app sends without waiting for a reply.
fn command(head: &[u8]) -> Request {
    Request { packet: packet(head), reply: None, timeout_ms: 0, retries: 0, settle_ms: 0 }
}

/// A section query. Its reply starts `80` and repeats the query's command and section.
fn query(section: Section) -> Request {
    let (cmd, code) = (section.query_cmd(), section.code());
    with_reply(&[QUERY, SECTION[0], SECTION[1], cmd, code], vec![(0, QUERY), (3, cmd), (4, code)], 0)
}

/// A section write, confirmed by the device's acknowledgement `00 3F 08 00 <section> …`.
fn section_write(section: Section, fields: &[u8], settle_ms: u32) -> Request {
    let cmd = section.write_cmd().expect("section is writable");
    let mut head = vec![WRITE, SECTION[0], SECTION[1], cmd, section.code()];
    head.extend_from_slice(fields);
    with_reply(&head, vec![(0, ACK), (1, SECTION[0]), (2, SECTION[1]), (4, section.code())], settle_ms)
}

fn band_query(slot: u8, band: u8) -> Request {
    with_reply(
        &[QUERY, EQ_BAND[0], EQ_BAND[1], slot, band],
        vec![(0, QUERY), (1, EQ_BAND[0]), (2, EQ_BAND[1]), (3, slot), (4, band)],
        0,
    )
}

/// The ten band queries of a slot.
fn slot_queries(slot: u8) -> impl Iterator<Item = Request> {
    (0..BANDS as u8).map(move |band| band_query(slot, band))
}

/// A band write: `01 09 1F <slot> <band>`, bytes 5 to 26 zero (the device computes its own filter),
/// then frequency, Q × 256, gain × 256 (16-bit little-endian), filter type and the slot's total gain.
fn band_write(slot: u8, band: u8, raw: RawBand, total_gain: i8) -> Request {
    let mut head = vec![WRITE, EQ_BAND[0], EQ_BAND[1], slot, band];
    head.resize(27, 0);
    head.extend_from_slice(&raw.freq_hz.to_le_bytes());
    head.extend_from_slice(&raw.q.to_le_bytes());
    head.extend_from_slice(&raw.gain.to_le_bytes());
    head.push(raw.filter_type);
    head.push(total_gain as u8);
    command(&head)
}

/// Driver for iBasso HID64 devices.
#[derive(Debug)]
pub struct Hid64Driver {
    model: &'static DeviceModel,
    profile: &'static Profile,
    volume: Option<u8>,
    /// Fields of the filter, codec, screen and UAC sections ([`Section::fields_index`]) as last read,
    /// with the driver's own writes since.
    sections: [Option<[u8; MAX_FIELDS]>; 4],
    /// The last non-zero EQ index known this session: the one the EQ switch turns back on.
    last_eq_index: Option<u8>,
    /// Bands of the custom slots (Custom 1 to 3).
    bands: [[Option<RawBand>; BANDS]; SLOTS],
    /// Total gain of each custom slot, in dB. Every band reply carries it.
    total_gain: [Option<i8>; SLOTS],
    firmware: Option<String>,
}

impl Hid64Driver {
    pub fn new(model: &'static DeviceModel, profile: &'static Profile) -> Self {
        Hid64Driver {
            model,
            profile,
            volume: None,
            sections: [None; 4],
            last_eq_index: None,
            bands: [[None; BANDS]; SLOTS],
            total_gain: [None; SLOTS],
            firmware: None,
        }
    }

    fn section(&self, section: Section) -> Option<[u8; MAX_FIELDS]> {
        self.sections[section.fields_index()?]
    }

    fn store(&mut self, section: Section, fields: [u8; MAX_FIELDS]) {
        if let Some(index) = section.fields_index() {
            self.sections[index] = Some(fields);
        }
    }

    /// The EQ index, once the filter section was read.
    fn eq_index(&self) -> Option<u8> {
        Some(self.section(Section::Filter)?[self.profile.eq_index_field()?])
    }

    /// The custom slot's bands, by device slot.
    pub fn bands(&self, slot: u8) -> Option<&[Option<RawBand>; BANDS]> {
        self.bands.get(usize::from(slot.checked_sub(FIRST_SLOT)?))
    }

    /// The fields a write of `section` sends: the known values, with `00` where the app always sends it.
    fn write_fields(&self, section: Section, fields: &[u8; MAX_FIELDS]) -> Vec<u8> {
        self.profile.fields(section).iter().zip(fields).map(|(&f, &v)| if f == Field::Zero { 0 } else { v }).collect()
    }

    /// The section a setting is read with.
    fn section_of(&self, id: SettingId) -> Option<Section> {
        match id {
            SettingId::Volume => Some(Section::Volume),
            SettingId::EqEnabled | SettingId::EqPreset => Some(Section::Filter),
            _ => self.profile.locate(id).map(|(s, ..)| s),
        }
    }

    /// The model's settings in `section`, with their known values.
    fn setting_updates(&self, section: Section) -> Vec<Update> {
        self.model
            .settings
            .iter()
            .filter(|spec| self.section_of(spec.id) == Some(section))
            .filter_map(|spec| self.value(spec.id).map(|value| Update::Setting { id: spec.id, value }))
            .collect()
    }

    /// Updates after the filter section changed: its settings, and the EQ, which may have become
    /// readable or unreadable.
    fn filter_updates(&self) -> Vec<Update> {
        let mut out = self.setting_updates(Section::Filter);
        out.push(Update::Eq);
        out
    }

    fn on_section(&mut self, r: &[u8]) -> Vec<Update> {
        let Some(section) = Section::from_code(r[4]) else { return Vec::new() };
        if r[3] != section.query_cmd() {
            return Vec::new();
        }
        match section {
            Section::Fpga => {
                let Some(&[major, minor, patch]) = r.get(5..8) else { return Vec::new() };
                // As the official app: a zero last part reads "30".
                let patch = if patch == 0 { "30".to_string() } else { format!("{patch:x}") };
                let version = format!("{major}.{minor:02}.{patch}");
                self.firmware = Some(version.clone());
                vec![Update::Firmware(version)]
            }
            Section::Volume => {
                // Left channel; the official app writes the same value to both.
                let Some(&left) = r.get(5) else { return Vec::new() };
                self.volume = Some(left);
                self.setting_updates(Section::Volume)
            }
            _ => {
                let len = self.profile.fields(section).len();
                let Some(bytes) = r.get(5..5 + len) else { return Vec::new() };
                let mut fields = [0; MAX_FIELDS];
                fields[..len].copy_from_slice(bytes);
                self.store(section, fields);
                if section != Section::Filter {
                    return self.setting_updates(section);
                }
                if let Some(eq) = self.eq_index().filter(|i| EQ_INDEXES.contains(i)) {
                    self.last_eq_index = Some(eq);
                }
                self.filter_updates()
            }
        }
    }

    fn on_band(&mut self, r: &[u8]) -> Vec<Update> {
        let Some(b) = r.get(..35) else { return Vec::new() };
        let (slot, band) = (b[3], usize::from(b[4]));
        let Some(index) = slot.checked_sub(FIRST_SLOT).map(usize::from).filter(|&i| i < SLOTS && band < BANDS) else {
            return Vec::new();
        };
        self.bands[index][band] = Some(RawBand {
            freq_hz: u16::from_le_bytes([b[27], b[28]]),
            q: u16::from_le_bytes([b[29], b[30]]),
            gain: i16::from_le_bytes([b[31], b[32]]),
            filter_type: b[33],
        });
        self.total_gain[index] = Some(b[34] as i8);
        // The selected slot's EQ, once every band of it is known.
        let selected = self.eq_index().and_then(custom_slot) == Some(slot);
        if selected && self.bands[index].iter().all(Option::is_some) { vec![Update::Eq] } else { Vec::new() }
    }

    /// Switches the EQ index, as the official app does: no write when it is unchanged, and after
    /// switching to a custom slot, a pause and then that slot's bands.
    fn switch_eq(&mut self, id: SettingId, index: u8) -> Result<Vec<Request>, Error> {
        let field = self.profile.eq_index_field().ok_or(Error::Unsupported(id))?;
        let mut fields = self.section(Section::Filter).ok_or(Error::NotReady(id))?;
        if fields[field] == index {
            return Ok(Vec::new());
        }
        fields[field] = index;
        self.store(Section::Filter, fields);
        if index != EQ_OFF {
            self.last_eq_index = Some(index);
        }
        let write = self.write_fields(Section::Filter, &fields);
        let Some(slot) = custom_slot(index) else { return Ok(vec![section_write(Section::Filter, &write, 0)]) };
        let mut out = vec![section_write(Section::Filter, &write, SLOT_SETTLE_MS)];
        out.extend(slot_queries(slot));
        Ok(out)
    }
}

impl Driver for Hid64Driver {
    fn model(&self) -> &'static DeviceModel {
        self.model
    }

    /// The official app's order: version, volume, filter, codec, screen, UAC, then the bands of
    /// Custom 1, 2 and 3.
    fn init_requests(&self) -> Vec<Request> {
        let mut out: Vec<Request> = Section::ALL.into_iter().map(query).collect();
        if self.model.eq.is_some() {
            out.extend((0..SLOTS as u8).flat_map(|i| slot_queries(FIRST_SLOT + i)));
        }
        out
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 5 {
            return Vec::new();
        }
        match (r[0], [r[1], r[2]]) {
            (QUERY, EQ_BAND) => self.on_band(r),
            (QUERY, SECTION) => self.on_section(r),
            // An acknowledgement confirms a write and is not applied (module docs). After a filter write
            // the EQ may have become readable or unreadable; the values are the driver's own.
            (ACK, SECTION) if r[4] == Section::Filter.code() => self.filter_updates(),
            _ => Vec::new(),
        }
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = self.model.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        match id {
            SettingId::Volume => {
                // No other setting shares the frame: no read needed. Both channels get the value, as in
                // the official app.
                let v = value as u8;
                self.volume = Some(v);
                Ok(vec![section_write(Section::Volume, &[v, v], 0)])
            }
            SettingId::EqEnabled => {
                let on = value == 1;
                match self.eq_index() {
                    None => Err(Error::NotReady(id)),
                    Some(index) if (index != EQ_OFF) == on => Ok(Vec::new()),
                    Some(_) => self.switch_eq(id, if on { self.last_eq_index.unwrap_or(CUSTOM_1) } else { EQ_OFF }),
                }
            }
            SettingId::EqPreset => self.switch_eq(id, value as u8),
            _ => {
                let (section, index, offset) = self.profile.locate(id).ok_or(Error::Unsupported(id))?;
                let mut fields = self.section(section).ok_or(Error::NotReady(id))?;
                fields[index] = (value + offset) as u8;
                self.store(section, fields);
                Ok(vec![section_write(section, &self.write_fields(section, &fields), 0)])
            }
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.model.setting(id)?;
        match id {
            SettingId::Volume => self.volume.map(i32::from),
            SettingId::EqEnabled => self.eq_index().map(|i| i32::from(i != EQ_OFF)),
            // While the EQ is off: the preset it turns back on with, if known.
            SettingId::EqPreset => match self.eq_index()? {
                EQ_OFF => self.last_eq_index.map(i32::from),
                index => Some(i32::from(index)),
            },
            _ => {
                let (section, index, offset) = self.profile.locate(id)?;
                Some(i32::from(self.section(section)?[index]) - offset)
            }
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    /// The selected custom slot's bands and total gain. `None` while the EQ is off or a built-in preset
    /// is selected (their bands cannot be read), before every band was read, or when a band has an
    /// unknown filter type.
    fn eq(&self) -> Option<Eq> {
        self.model.eq?;
        let index = self.eq_index()?;
        let slot = usize::from(custom_slot(index)? - FIRST_SLOT);
        let bands = self.bands[slot].iter().map(|b| b.and_then(RawBand::band)).collect::<Option<Vec<_>>>()?;
        Some(Eq { preamp_db: f64::from(self.total_gain[slot]?), bands, preset: Some(index) })
    }

    /// Writes the bands and total gain into the selected custom slot, as the official app does: ten band
    /// writes, "EQ done" and a save to flash, none of them answered. Then reads the slot back, since a
    /// band write may be dropped unnoticed. The EQ's preset number is ignored.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.model.eq.ok_or(Error::NoEq)?;
        let index = self.eq_index().ok_or(Error::EqNotReady)?;
        let Some(slot) = custom_slot(index) else {
            return Err(Error::InvalidEq(if index == EQ_OFF {
                "turn the EQ on and choose Custom 1, 2 or 3 first".into()
            } else {
                "built-in presets cannot be changed; choose Custom 1, 2 or 3".into()
            }));
        };
        spec.validate(eq).map_err(Error::InvalidEq)?;
        let total_gain = i8::try_from(js_round(eq.preamp_db) as i64)
            .map_err(|_| Error::InvalidEq("total gain out of range".into()))?;
        let mut out = Vec::with_capacity(2 * BANDS + 2);
        for (band, value) in eq.bands.iter().enumerate() {
            out.push(band_write(slot, band as u8, RawBand::from_band(value)?, total_gain));
        }
        // The band mask 0x3FF, written as bytes by the official app.
        out.push(command(&[WRITE, EQ_DONE[0], EQ_DONE[1], slot, 0x00, 0xFF, 0xFF]));
        out.push(command(&[WRITE, EQ_SAVE[0], EQ_SAVE[1], 0x00, 0x00, 0x02]));
        out.extend(slot_queries(slot));
        Ok(out)
    }
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn hid(product_id: u16) -> HidId {
    HidId { vendor_id: VENDOR_ID_HID64, product_id }
}

const GAIN_3: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Mid"), choice(2, "high", "High")];
const DAC_GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// DC04 Ultra and Macchiato: the official app's "phase" set, with the same meanings as the DC-Tonfa's.
/// Its short labels; the DC04U screen spells them "PhaseComp Fast RollOff" and so on.
const PHASE_FILTERS: &[Choice] = &[
    choice(0, "phase_comp_fast", "Phase-comp Fast"),
    choice(1, "phase_comp_slow", "Phase-comp Slow"),
    choice(2, "low_latency_fast", "Low-lat Fast"),
    choice(3, "low_latency_slow", "Low-lat Slow"),
    choice(4, "nos", "NOS"),
];

/// D18 (the official app's "standard" set).
const D18_FILTERS: &[Choice] = &[
    choice(0, "fast", "Fast Roll-off"),
    choice(1, "slow", "Slow Roll-off"),
    choice(2, "ld_fast", "LD Fast Roll-off"),
    choice(3, "ld_slow", "LD Slow Roll-off"),
    choice(4, "nos", "NOS"),
];

const DRE: &[Choice] = &[choice(0, "off", "Off"), choice(1, "on", "On"), choice(2, "optimized", "Optimized")];

/// "DAC Analog Supply".
const ANALOG_SUPPLY: &[Choice] = &[choice(0, "class_ab", "Class AB"), choice(1, "class_h", "Class H")];

const SCREEN_ROTATION: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "flipped", "Flipped 180°")];

const SCREEN_TIMEOUT: &[Choice] = &[
    choice(0, "10s", "10 seconds"),
    choice(1, "20s", "20 seconds"),
    choice(2, "30s", "30 seconds"),
    choice(3, "always_on", "Always on"),
];

const LANGUAGES: &[Choice] =
    &[choice(0, "english", "English"), choice(1, "chinese", "Chinese"), choice(2, "japanese", "Japanese")];

/// The D18 numbers its languages differently; the official app lists them in this order.
const D18_LANGUAGES: &[Choice] =
    &[choice(1, "english", "English"), choice(0, "chinese", "Chinese"), choice(2, "japanese", "Japanese")];

const THEME_COLORS: &[Choice] = &[
    choice(0, "pink", "Pink"),
    choice(1, "gold", "Gold"),
    choice(2, "yellow", "Yellow"),
    choice(3, "green", "Green"),
    choice(4, "cyan", "Cyan"),
    choice(5, "blue", "Blue"),
    choice(6, "purple", "Purple"),
];

/// In the official app's order.
const THEME_MODES: &[Choice] = &[choice(1, "static", "Static"), choice(0, "dynamic", "Dynamic")];

/// The EQ index without "off" (that is `eq_enabled`). Only the custom slots can be edited.
const EQ_PRESETS: &[Choice] = &[
    choice(1, "jazz", "Jazz"),
    choice(2, "pop", "Pop"),
    choice(3, "rock", "Rock"),
    choice(4, "dance", "Dance"),
    choice(5, "rnb", "R&B"),
    choice(6, "classical", "Classical"),
    choice(7, "hip_hop", "Hip-Hop"),
    choice(8, "custom1", "Custom 1"),
    choice(9, "custom2", "Custom 2"),
    choice(10, "custom3", "Custom 3"),
];

const VOLUME: SettingSpec = spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 });
const BALANCE: SettingSpec =
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -10, max: 10, step: 1 });
const EQ_ENABLED: SettingSpec = spec(SettingId::EqEnabled, "EQ", SettingKind::Toggle);
const EQ_PRESET: SettingSpec = spec(SettingId::EqPreset, "EQ Preset", SettingKind::Choice(EQ_PRESETS));

/// The official app's flat EQ ("Reset"): low shelf, eight peaks and a high shelf, Q 0.7, 0 dB.
const FLAT: &[EqBand] = &[
    EqBand { freq_hz: 32.0, q: 0.7, gain_db: 0.0, filter: FilterType::LowShelf },
    EqBand::peaking(64.0, 0.7, 0.0),
    EqBand::peaking(125.0, 0.7, 0.0),
    EqBand::peaking(250.0, 0.7, 0.0),
    EqBand::peaking(500.0, 0.7, 0.0),
    EqBand::peaking(1000.0, 0.7, 0.0),
    EqBand::peaking(2000.0, 0.7, 0.0),
    EqBand::peaking(4000.0, 0.7, 0.0),
    EqBand::peaking(8000.0, 0.7, 0.0),
    EqBand { freq_hz: 16_000.0, q: 0.7, gain_db: 0.0, filter: FilterType::HighShelf },
];

/// Ranges of the official app's band editor. The device computes its own filters; the sample rate is
/// the one the official app draws curves at. Official presets come from a vendor server file and are
/// not included.
static HID64_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 10.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 12.0, step: 1.0 },
    sample_rate_hz: 48_000.0,
    default_bands: FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[8, 9, 10] }),
};

static DC04_ULTRA_PROFILE: Profile = Profile {
    filter: &[setting(DigitalFilter), Field::EqIndex, setting(Dre)],
    codec: &[setting(CoaxialOutput), Field::Setting(SettingId::Balance, BALANCE_CENTRE), setting(Gain)],
    screen: &[
        setting(ScreenRotation),
        Field::Setting(OpVoltage, -OP_VOLTAGE_BASE),
        setting(ScreenTimeout),
        setting(DeviceLanguage),
        setting(ThemeColor),
    ],
    // F0 is the USB Audio Class mode and F4 the screen brightness: neither is offered by the app here.
    uac: &[Field::Keep, setting(AmpMode), setting(MicInput), setting(ThemeMode), Field::Keep],
};

/// As the DC04 Ultra, but the app shows neither the OP voltage nor the theme colour.
static MACCHIATO_PROFILE: Profile = Profile {
    filter: DC04_ULTRA_PROFILE.filter,
    codec: DC04_ULTRA_PROFILE.codec,
    screen: &[setting(ScreenRotation), Field::Keep, setting(ScreenTimeout), setting(DeviceLanguage), Field::Keep],
    uac: DC04_ULTRA_PROFILE.uac,
};

/// The app always writes the filter section's F2 as 0, and does not show the coaxial output (codec F0),
/// the input mode (screen F1) or the amp mode (UAC F1).
static D18_PROFILE: Profile = Profile {
    filter: &[setting(DigitalFilter), Field::EqIndex, Field::Zero],
    codec: &[Field::Keep, Field::Setting(SettingId::Balance, BALANCE_CENTRE), setting(DacGain), setting(Gain)],
    screen: &[setting(ScreenRotation), Field::Keep, setting(ScreenTimeout), setting(DeviceLanguage)],
    uac: &[Field::Keep, Field::Keep, setting(MicInput)],
};

const DC04_ULTRA_SETTINGS: &[SettingSpec] = &[
    VOLUME,
    BALANCE,
    spec(Gain, "Gain Level", SettingKind::Choice(GAIN_3)),
    spec(DigitalFilter, "Digital Filter", SettingKind::Choice(PHASE_FILTERS)),
    spec(Dre, "DRE Dynamic Range", SettingKind::Choice(DRE)),
    spec(AmpMode, "DAC Analog Supply", SettingKind::Choice(ANALOG_SUPPLY)),
    // 4.0 to 6.0 V, as the official app's slider.
    SettingSpec {
        id: OpVoltage,
        label: "Amp OP Voltage",
        kind: SettingKind::Range { min: 40, max: 60, step: 1 },
        unit: Unit { symbol: "V", decimals: 1 },
    },
    spec(CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(MicInput, "Recording", SettingKind::Toggle),
    spec(ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
    spec(DeviceLanguage, "Device Language", SettingKind::Choice(LANGUAGES)),
    spec(ThemeColor, "Device Theme Color", SettingKind::Choice(THEME_COLORS)),
    spec(ThemeMode, "Theme Mode", SettingKind::Choice(THEME_MODES)),
    EQ_ENABLED,
    EQ_PRESET,
];

const MACCHIATO_SETTINGS: &[SettingSpec] = &[
    VOLUME,
    BALANCE,
    spec(Gain, "Gain Level", SettingKind::Choice(GAIN_3)),
    spec(DigitalFilter, "Digital Filter", SettingKind::Choice(PHASE_FILTERS)),
    spec(Dre, "DRE Dynamic Range", SettingKind::Choice(DRE)),
    spec(AmpMode, "DAC Analog Supply", SettingKind::Choice(ANALOG_SUPPLY)),
    spec(CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(MicInput, "Recording", SettingKind::Toggle),
    spec(ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
    spec(DeviceLanguage, "Device Language", SettingKind::Choice(LANGUAGES)),
    spec(ThemeMode, "Theme Mode", SettingKind::Choice(THEME_MODES)),
    EQ_ENABLED,
    EQ_PRESET,
];

const D18_SETTINGS: &[SettingSpec] = &[
    VOLUME,
    BALANCE,
    spec(Gain, "AMP Gain", SettingKind::Choice(GAIN_3)),
    spec(DacGain, "DAC Gain", SettingKind::Choice(DAC_GAIN)),
    spec(DigitalFilter, "Digital Filter", SettingKind::Choice(D18_FILTERS)),
    spec(MicInput, "Mic", SettingKind::Toggle),
    spec(ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
    spec(DeviceLanguage, "Device Language", SettingKind::Choice(D18_LANGUAGES)),
    EQ_ENABLED,
    EQ_PRESET,
];

fn open_dc04_ultra() -> Box<dyn Driver> {
    Box::new(Hid64Driver::new(&DC04_ULTRA, &DC04_ULTRA_PROFILE))
}

fn open_macchiato() -> Box<dyn Driver> {
    Box::new(Hid64Driver::new(&MACCHIATO, &MACCHIATO_PROFILE))
}

fn open_d18() -> Box<dyn Driver> {
    Box::new(Hid64Driver::new(&D18, &D18_PROFILE))
}

/// iBasso DC04 Ultra (`docs/protocols/ibasso/dc04-ultra.md`). The official app calls it DC04U, and PID
/// `0x088A` "DC04U 7.1". It has no product string for it.
pub static DC04_ULTRA: DeviceModel = DeviceModel {
    id: "ibasso.dc04-ultra",
    vendor: "iBasso",
    name: "DC04 Ultra",
    verified: false,
    hid_ids: &[hid(0x0883), hid(0x0884), hid(0x088A)],
    product_names: &[],
    name_filters: &[],
    settings: DC04_ULTRA_SETTINGS,
    eq: Some(&HID64_EQ),
    open: open_dc04_ultra,
};

/// iBasso Jr. Macchiato (`docs/protocols/ibasso/macchiato.md`). The official app has no product string
/// for it.
pub static MACCHIATO: DeviceModel = DeviceModel {
    id: "ibasso.macchiato",
    vendor: "iBasso",
    name: "Macchiato",
    verified: false,
    hid_ids: &[hid(0x0881), hid(0x0882)],
    product_names: &[],
    name_filters: &[],
    settings: MACCHIATO_SETTINGS,
    eq: Some(&HID64_EQ),
    open: open_macchiato,
};

/// iBasso D18 (`docs/protocols/ibasso/d18.md`).
pub static D18: DeviceModel = DeviceModel {
    id: "ibasso.d18",
    vendor: "iBasso",
    name: "D18",
    verified: false,
    hid_ids: &[hid(0x0885), hid(0x0886)],
    product_names: &["D18"],
    name_filters: &[],
    settings: D18_SETTINGS,
    eq: Some(&HID64_EQ),
    open: open_d18,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::identify;
    use crate::transport::HidDeviceInfo;
    use SettingId::*;

    // Expected frames below are those the official iBasso UAC web app (https://ibasso.com/uac/, main
    // bundle assets/index-CGS7YA-J.js, Last-Modified 24 Nov 2026, downloaded 2026-12-06) builds; replies
    // follow its parser. None of them has been checked on hardware by dacctl.

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A frame as listed in the docs, zero-padded to the 63-byte report.
    fn padded(s: &str) -> Vec<u8> {
        let mut v = hex(s);
        v.resize(REPORT_LEN, 0);
        v
    }

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    /// The single write a setting change sends.
    fn only(requests: Result<Vec<Request>, Error>) -> Vec<u8> {
        let requests = requests.expect("set should succeed");
        assert_eq!(requests.len(), 1, "{requests:?}");
        requests[0].packet.data().to_vec()
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    fn driver(model: &'static DeviceModel) -> Hid64Driver {
        let profile = match model.id {
            "ibasso.dc04-ultra" => &DC04_ULTRA_PROFILE,
            "ibasso.macchiato" => &MACCHIATO_PROFILE,
            _ => &D18_PROFILE,
        };
        Hid64Driver::new(model, profile)
    }

    /// A reply to a band query: frequency, Q × 256, gain × 256, type and total gain where the official
    /// app reads them.
    fn band_reply(slot: u8, band: u8, freq: u16, q: u16, gain: i16, filter_type: u8, total: i8) -> Vec<u8> {
        let mut r = vec![QUERY, 0x09, 0x1F, slot, band];
        r.resize(27, 0);
        r.extend(freq.to_le_bytes());
        r.extend(q.to_le_bytes());
        r.extend(gain.to_le_bytes());
        r.extend([filter_type, total as u8]);
        r.resize(REPORT_LEN, 0);
        r
    }

    /// The official app's flat bands (Q 0.7 = 179/256).
    fn flat_reply(slot: u8, band: u8) -> Vec<u8> {
        let freqs = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
        let filter_type = match band {
            0 => 1,
            9 => 3,
            _ => 2,
        };
        band_reply(slot, band, freqs[usize::from(band)], 179, 0, filter_type, 0)
    }

    /// Plausible replies to every init query, in the official app's reply format.
    fn reply_to(model: &DeviceModel, request: &[u8]) -> Option<Vec<u8>> {
        let d18 = model.id == "ibasso.d18";
        Some(padded(match (request[1], request[3], request[4]) {
            (0x3F, 0x58, 0xF0) => "80 3F 08 58 F0 01 36 00",
            (0x3F, 0x42, 0x10) => "80 3F 08 42 10 28 28",
            (0x3F, 0x59, 0x20) if d18 => "80 3F 08 59 20 01 00",
            (0x3F, 0x59, 0x20) => "80 3F 08 59 20 01 00 02",
            (0x3F, 0x60, 0x30) if d18 => "80 3F 08 60 30 01 0A 01 02",
            (0x3F, 0x60, 0x30) => "80 3F 08 60 30 00 0A 01",
            (0x3F, 0x61, 0x40) if d18 => "80 3F 08 61 40 00 03 02 01",
            // The screen fields of the community acknowledgement below.
            (0x3F, 0x61, 0x40) => "80 3F 08 61 40 00 05 02 00 04",
            (0x3F, 0x63, 0x50) if d18 => "80 3F 08 63 50 01 01 00",
            (0x3F, 0x63, 0x50) => "80 3F 08 63 50 01 00 00 01 05",
            (0x09, slot, band) => return Some(flat_reply(slot, band)),
            _ => return None,
        }))
    }

    /// A driver that has read a plausible state, as a runner would at init.
    fn connected(model: &'static DeviceModel) -> Hid64Driver {
        let mut d = driver(model);
        for request in d.init_requests() {
            let r = reply_to(model, request.packet.data()).expect("every init query has a reply");
            assert!(request.is_reply(REPORT_ID, &r), "{:02X?}", &r[..6]);
            d.handle_input(REPORT_ID, &r);
        }
        d
    }

    #[test]
    fn init_reads_like_the_official_app() {
        for model in [&DC04_ULTRA, &MACCHIATO, &D18] {
            let requests = driver(model).init_requests();
            let mut expected: Vec<Vec<u8>> = [
                "80 3F 08 58 F0",
                "80 3F 08 42 10",
                "80 3F 08 59 20",
                "80 3F 08 60 30",
                "80 3F 08 61 40",
                "80 3F 08 63 50",
            ]
            .map(padded)
            .to_vec();
            for slot in [7, 8, 9] {
                expected.extend((0..10).map(|band| padded(&format!("80 09 1F {slot:02X} {band:02X}"))));
            }
            assert_eq!(data(&requests), expected, "{}", model.id);
            for r in &requests {
                assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
                assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (200, 2, 0));
            }
        }
    }

    #[test]
    fn queries_wait_for_their_own_reply() {
        let requests = driver(&DC04_ULTRA).init_requests();
        let screen = &requests[4];
        assert!(screen.is_reply(REPORT_ID, &padded("80 3F 08 61 40 00 05 02 00 04")));
        // Another section, an acknowledgement, another report id.
        assert!(!screen.is_reply(REPORT_ID, &padded("80 3F 08 60 30 00 0A 01")));
        assert!(!screen.is_reply(REPORT_ID, &padded("00 3F 08 00 40 00 05 02 00 04")));
        assert!(!screen.is_reply(0x07, &padded("80 3F 08 61 40 00 05 02 00 04")));
        // A band query waits for its own slot and band.
        let band = &requests[6 + 10 + 3];
        assert_eq!(band.packet.data()[..5], [0x80, 0x09, 0x1F, 0x08, 0x03]);
        assert!(band.is_reply(REPORT_ID, &flat_reply(8, 3)));
        assert!(!band.is_reply(REPORT_ID, &flat_reply(8, 4)));
        assert!(!band.is_reply(REPORT_ID, &flat_reply(7, 3)));
    }

    #[test]
    fn replies_set_the_state() {
        let mut d = driver(&DC04_ULTRA);
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("80 3F 08 58 F0 01 36 00")),
            vec![Update::Firmware("1.54.30".into())]
        );
        assert_eq!(d.handle_input(REPORT_ID, &padded("80 3F 08 42 10 28 28")), vec![setting(Volume, 40)]);
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 02 03 01")),
            vec![setting(DigitalFilter, 2), setting(Dre, 1), setting(EqEnabled, 1), setting(EqPreset, 3), Update::Eq]
        );
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("80 3F 08 60 30 01 07 02")),
            vec![setting(Balance, -3), setting(Gain, 2), setting(CoaxialOutput, 1)]
        );
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("80 3F 08 61 40 01 14 03 02 06")),
            vec![
                setting(OpVoltage, 60),
                setting(ScreenRotation, 1),
                setting(ScreenTimeout, 3),
                setting(DeviceLanguage, 2),
                setting(ThemeColor, 6)
            ]
        );
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("80 3F 08 63 50 02 01 01 00 07")),
            vec![setting(AmpMode, 1), setting(MicInput, 1), setting(ThemeMode, 0)]
        );
    }

    #[test]
    fn firmware_version_reads_like_the_official_app() {
        let mut d = driver(&D18);
        d.handle_input(REPORT_ID, &padded("80 3F 08 58 F0 01 36 0A"));
        assert_eq!(d.firmware(), Some("1.54.a"));
        d.handle_input(REPORT_ID, &padded("80 3F 08 58 F0 03 05 2F"));
        assert_eq!(d.firmware(), Some("3.05.2f"));
    }

    #[test]
    fn volume_needs_no_prior_state() {
        let mut d = driver(&DC04_ULTRA);
        let requests = d.set(Volume, 37).unwrap();
        assert_eq!(data(&requests), vec![padded("01 3F 08 01 10 25 25")]);
        assert_eq!(d.value(Volume), Some(37));
        // Confirmed by the acknowledgement of the volume section.
        assert!(requests[0].is_reply(REPORT_ID, &padded("00 3F 08 00 10 25 25")));
        assert!(!requests[0].is_reply(REPORT_ID, &padded("00 3F 08 00 20 25 25")));
        assert_eq!(d.set(Volume, 101), Err(Error::OutOfRange { id: Volume, value: 101 }));
    }

    #[test]
    fn section_writes_wait_for_the_section_read() {
        for model in [&DC04_ULTRA, &MACCHIATO, &D18] {
            let mut d = driver(model);
            for spec in model.settings.iter().filter(|s| s.id != Volume) {
                let value = match spec.kind {
                    SettingKind::Range { min, .. } => min,
                    SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                    SettingKind::Toggle => 1,
                    SettingKind::Choice(c) => c[0].value,
                };
                assert_eq!(d.set(spec.id, value), Err(Error::NotReady(spec.id)), "{} {}", model.id, spec.id.key());
            }
        }
    }

    /// Only the read sections become writable: in particular the UAC section, whose F0 is the USB mode.
    #[test]
    fn each_section_is_written_only_after_it_was_read() {
        let mut d = driver(&DC04_ULTRA);
        d.handle_input(REPORT_ID, &padded("80 3F 08 61 40 00 05 02 00 04"));
        assert!(d.set(ScreenTimeout, 3).is_ok());
        assert_eq!(d.set(MicInput, 1), Err(Error::NotReady(MicInput)));
        assert_eq!(d.set(Gain, 1), Err(Error::NotReady(Gain)));
        assert_eq!(d.set(DigitalFilter, 1), Err(Error::NotReady(DigitalFilter)));
        assert_eq!(d.set(EqPreset, 8), Err(Error::NotReady(EqPreset)));
    }

    #[test]
    fn dc04_ultra_writes_keep_the_other_fields() {
        let mut d = connected(&DC04_ULTRA);
        // Filter: filter 1, EQ index 0, DRE 2.
        assert_eq!(only(d.set(DigitalFilter, 4)), padded("01 3F 08 11 20 04 00 02"));
        assert_eq!(only(d.set(Dre, 0)), padded("01 3F 08 11 20 04 00 00"));
        // Codec: coax 0, balance 10, gain 1.
        assert_eq!(only(d.set(Gain, 2)), padded("01 3F 08 19 30 00 0A 02"));
        assert_eq!(only(d.set(Balance, -10)), padded("01 3F 08 19 30 00 00 02"));
        assert_eq!(only(d.set(Balance, 10)), padded("01 3F 08 19 30 00 14 02"));
        assert_eq!(only(d.set(CoaxialOutput, 1)), padded("01 3F 08 19 30 01 14 02"));
        // Screen: rotation 0, OP voltage 5 (4.5 V), timeout 2, language 0, colour 4.
        assert_eq!(only(d.set(ScreenTimeout, 3)), padded("01 3F 08 19 40 00 05 03 00 04"));
        assert_eq!(only(d.set(ScreenRotation, 1)), padded("01 3F 08 19 40 01 05 03 00 04"));
        assert_eq!(only(d.set(DeviceLanguage, 2)), padded("01 3F 08 19 40 01 05 03 02 04"));
        assert_eq!(only(d.set(ThemeColor, 6)), padded("01 3F 08 19 40 01 05 03 02 06"));
        // UAC: F0 (USB mode 1) and F4 (brightness 5) are written back as read.
        assert_eq!(only(d.set(AmpMode, 1)), padded("01 3F 08 21 50 01 01 00 01 05"));
        assert_eq!(only(d.set(MicInput, 1)), padded("01 3F 08 21 50 01 01 01 01 05"));
        assert_eq!(only(d.set(ThemeMode, 0)), padded("01 3F 08 21 50 01 01 01 00 05"));
        assert_eq!(
            (d.value(Balance), d.value(Gain), d.value(ThemeMode), d.value(MicInput)),
            (Some(10), Some(2), Some(0), Some(1))
        );
    }

    #[test]
    fn op_voltage_is_tenths_of_a_volt_from_four() {
        let mut d = connected(&DC04_ULTRA);
        assert_eq!(d.value(OpVoltage), Some(45));
        assert_eq!(only(d.set(OpVoltage, 40)), padded("01 3F 08 19 40 00 00 02 00 04"));
        assert_eq!(only(d.set(OpVoltage, 60)), padded("01 3F 08 19 40 00 14 02 00 04"));
        assert_eq!(only(d.set(OpVoltage, 52)), padded("01 3F 08 19 40 00 0C 02 00 04"));
        for bad in [39, 61, 0, 20] {
            assert_eq!(d.set(OpVoltage, bad), Err(Error::OutOfRange { id: OpVoltage, value: bad }));
        }
        let spec = DC04_ULTRA.setting(OpVoltage).unwrap();
        assert_eq!(spec.unit, Unit { symbol: "V", decimals: 1 });
    }

    #[test]
    fn writes_are_confirmed_by_the_acknowledgement_and_it_is_not_applied() {
        let mut d = connected(&DC04_ULTRA);
        let write = d.set(ScreenTimeout, 2).unwrap();
        // An acknowledgement a real DC04 Ultra (firmware 1.54.30) sent for a screen write, as published by
        // the community project ibasso-control (not a dacctl capture).
        let ack = padded("00 3F 08 00 40 00 05 02 00 04");
        assert!(write[0].is_reply(REPORT_ID, &ack));
        assert_eq!((write[0].timeout_ms, write[0].retries), (200, 2));
        // A late acknowledgement of an older write must not roll a newer value back.
        assert_eq!(only(d.set(ScreenTimeout, 3)), padded("01 3F 08 19 40 00 05 03 00 04"));
        assert!(d.handle_input(REPORT_ID, &ack).is_empty());
        assert_eq!(d.value(ScreenTimeout), Some(3));
        // Nor a volume acknowledgement.
        d.set(Volume, 50).unwrap();
        assert!(d.handle_input(REPORT_ID, &padded("00 3F 08 00 10 20 20")).is_empty());
        assert_eq!(d.value(Volume), Some(50));
    }

    #[test]
    fn macchiato_keeps_the_fields_its_app_does_not_show() {
        let mut d = connected(&MACCHIATO);
        // OP voltage (F1) and theme colour (F4) are written back as read.
        assert_eq!(only(d.set(ScreenTimeout, 0)), padded("01 3F 08 19 40 00 05 00 00 04"));
        assert_eq!(only(d.set(DeviceLanguage, 1)), padded("01 3F 08 19 40 00 05 00 01 04"));
        for id in [OpVoltage, ThemeColor, DacGain] {
            assert_eq!(d.set(id, 0), Err(Error::Unsupported(id)));
            assert_eq!(d.value(id), None);
        }
        assert_eq!(only(d.set(Gain, 0)), padded("01 3F 08 19 30 00 0A 00"));
        assert_eq!(only(d.set(ThemeMode, 1)), padded("01 3F 08 21 50 01 00 00 01 05"));
    }

    #[test]
    fn d18_has_its_own_layout() {
        let mut d = connected(&D18);
        // Codec: coax 1 (kept, not shown), balance 10, DAC gain 1, amp gain 2.
        assert_eq!((d.value(DacGain), d.value(Gain), d.value(Balance)), (Some(1), Some(2), Some(0)));
        assert_eq!(only(d.set(Gain, 0)), padded("01 3F 08 19 30 01 0A 01 00"));
        assert_eq!(only(d.set(DacGain, 0)), padded("01 3F 08 19 30 01 0A 00 00"));
        assert_eq!(only(d.set(Balance, 3)), padded("01 3F 08 19 30 01 0D 00 00"));
        // Filter: F2 is always written as 0.
        let mut d = driver(&D18);
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 00 05"));
        assert_eq!(only(d.set(DigitalFilter, 4)), padded("01 3F 08 11 20 04 00 00"));
        // Screen: rotation, input mode (kept), timeout, language.
        let mut d = connected(&D18);
        assert_eq!(only(d.set(ScreenTimeout, 3)), padded("01 3F 08 19 40 00 03 03 01"));
        // UAC: USB mode and amp mode kept, mic.
        assert_eq!(only(d.set(MicInput, 1)), padded("01 3F 08 21 50 01 01 01"));
        for id in [CoaxialOutput, AmpMode, Dre, OpVoltage, ThemeColor, ThemeMode] {
            assert_eq!(d.set(id, 0), Err(Error::Unsupported(id)), "{}", id.key());
        }
    }

    #[test]
    fn d18_numbers_its_languages_like_its_app() {
        let mut d = connected(&D18);
        // Language 1 is English on the D18.
        assert_eq!(d.value(DeviceLanguage), Some(1));
        let languages = match D18.setting(DeviceLanguage).unwrap().kind {
            SettingKind::Choice(c) => c.iter().map(|c| (c.value, c.label)).collect::<Vec<_>>(),
            _ => unreachable!(),
        };
        assert_eq!(languages, [(1, "English"), (0, "Chinese"), (2, "Japanese")]);
        assert_eq!(only(d.set(DeviceLanguage, 0)), padded("01 3F 08 19 40 00 03 02 00"));
        assert_eq!(d.set(DeviceLanguage, 3), Err(Error::OutOfRange { id: DeviceLanguage, value: 3 }));
    }

    #[test]
    fn values_outside_the_apps_choices_are_refused() {
        let mut d = connected(&DC04_ULTRA);
        for (id, bad) in [(DigitalFilter, 5), (Dre, 3), (AmpMode, 2), (Gain, 3), (ScreenTimeout, 4), (ThemeColor, 7)] {
            assert_eq!(d.set(id, bad), Err(Error::OutOfRange { id, value: bad }));
        }
        for (id, bad) in [(Balance, 11), (Balance, -11), (EqPreset, 0), (EqPreset, 11), (MicInput, 2)] {
            assert_eq!(d.set(id, bad), Err(Error::OutOfRange { id, value: bad }));
        }
        let mut d = connected(&D18);
        assert_eq!(d.set(DacGain, 2), Err(Error::OutOfRange { id: DacGain, value: 2 }));
    }

    #[test]
    fn foreign_and_short_reports_are_ignored() {
        let mut d = driver(&DC04_ULTRA);
        assert!(d.handle_input(0x07, &padded("80 3F 08 61 40 00 05 02 00 04")).is_empty());
        assert!(d.handle_input(0, &padded("80 3F 08 61 40 00 05 02 00 04")).is_empty());
        assert!(d.handle_input(REPORT_ID, &hex("80 3F 08 61")).is_empty());
        assert!(d.handle_input(REPORT_ID, &hex("80 3F 08 61 40 00 05")).is_empty());
        // A section reply whose command does not belong to the section, and an unknown section.
        assert!(d.handle_input(REPORT_ID, &padded("80 3F 08 60 40 00 05 02 00 04")).is_empty());
        assert!(d.handle_input(REPORT_ID, &padded("80 3F 08 22 11 00")).is_empty());
        // A short band reply, and bands of slots that are not custom slots.
        assert!(d.handle_input(REPORT_ID, &hex("80 09 1F 07 00 00")).is_empty());
        d.handle_input(REPORT_ID, &band_reply(6, 0, 32, 179, 0, 1, 0));
        d.handle_input(REPORT_ID, &band_reply(10, 0, 32, 179, 0, 1, 0));
        d.handle_input(REPORT_ID, &band_reply(7, 10, 32, 179, 0, 1, 0));
        assert!(d.bands.iter().flatten().all(Option::is_none));
        assert_eq!(d.value(ScreenTimeout), None);
    }

    #[test]
    fn identifies_every_usb_id_and_the_d18_product_name() {
        let id = |pid, name| {
            identify(&HidDeviceInfo { vendor_id: 0x0661, product_id: pid, product_name: name }).map(|m| m.id)
        };
        for pid in [0x0883, 0x0884, 0x088A] {
            assert_eq!(id(pid, ""), Some("ibasso.dc04-ultra"));
        }
        for pid in [0x0881, 0x0882] {
            assert_eq!(id(pid, ""), Some("ibasso.macchiato"));
        }
        for pid in [0x0885, 0x0886] {
            assert_eq!(id(pid, ""), Some("ibasso.d18"));
        }
        assert_eq!(id(0x0999, " d18 "), Some("ibasso.d18"));
        // Kailish is not supported.
        assert_eq!(id(0x0887, ""), None);
        assert_eq!(id(0x088B, ""), None);
        for model in [&DC04_ULTRA, &MACCHIATO, &D18] {
            assert!(!model.verified);
        }
    }

    // EQ

    #[test]
    fn eq_is_the_selected_custom_slot() {
        let mut d = connected(&DC04_ULTRA);
        // The EQ is off after init: nothing to read.
        assert_eq!(d.value(EqEnabled), Some(0));
        assert_eq!(d.value(EqPreset), None);
        assert_eq!(d.eq(), None);
        // Custom 2 = device slot 8. Its bands, as read at init.
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 09 02"));
        let eq = d.eq().unwrap();
        assert_eq!(eq.preset, Some(9));
        assert_eq!(eq.preamp_db, 0.0);
        assert_eq!(eq.bands, FLAT);
        // A built-in preset: no bands to read.
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 05 02")),
            vec![setting(DigitalFilter, 1), setting(Dre, 2), setting(EqEnabled, 1), setting(EqPreset, 5), Update::Eq]
        );
        assert_eq!(d.eq(), None);
        // Off again: the preset is the last one known.
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 00 02"));
        assert_eq!((d.value(EqEnabled), d.value(EqPreset), d.eq()), (Some(0), Some(5), None));
    }

    #[test]
    fn bands_read_like_the_official_app() {
        let mut d = connected(&DC04_ULTRA);
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 08 02"));
        // Low shelf 32 Hz, Q 179/256 = 0.70, −3.5 dB; total −6 dB.
        assert_eq!(d.handle_input(REPORT_ID, &band_reply(7, 0, 32, 179, -896, 1, -6)), vec![Update::Eq]);
        // Peak 1000 Hz, Q 361/256 = 1.41, 589/256 = 2.30 dB.
        d.handle_input(REPORT_ID, &band_reply(7, 5, 1000, 361, 589, 2, -6));
        // All pass, 32/256 dB rounds to 0.13 as in the app.
        d.handle_input(REPORT_ID, &band_reply(7, 9, 20_000, 2560, 32, 7, -6));
        let eq = d.eq().unwrap();
        assert_eq!(eq.preamp_db, -6.0);
        assert_eq!(eq.bands[0], EqBand { freq_hz: 32.0, q: 0.7, gain_db: -3.5, filter: FilterType::LowShelf });
        assert_eq!(eq.bands[5], EqBand::peaking(1000.0, 1.41, 2.3));
        assert_eq!(eq.bands[9], EqBand { freq_hz: 20_000.0, q: 10.0, gain_db: 0.13, filter: FilterType::AllPass });
        assert_eq!(d.bands(7).unwrap()[5], Some(RawBand { freq_hz: 1000, q: 361, gain: 589, filter_type: 2 }));
        // Bands of another slot are kept but do not change the EQ.
        assert!(d.handle_input(REPORT_ID, &band_reply(9, 0, 50, 256, 0, 2, 3)).is_empty());
        assert_eq!(d.eq().unwrap().preamp_db, -6.0);
    }

    #[test]
    fn filter_types_map_like_the_official_app() {
        let codes: Vec<_> = FILTER_CODES.iter().map(|&(code, t)| (code, t.key())).collect();
        assert_eq!(
            codes,
            [
                (1, "low_shelf"),
                (2, "peaking"),
                (3, "high_shelf"),
                (4, "low_pass"),
                (5, "high_pass"),
                (6, "band_pass"),
                (7, "all_pass")
            ]
        );
        // A slot with an unknown type has no EQ to show.
        let mut d = connected(&DC04_ULTRA);
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 08 02"));
        d.handle_input(REPORT_ID, &band_reply(7, 3, 250, 179, 0, 0, 0));
        assert_eq!(d.eq(), None);
        d.handle_input(REPORT_ID, &band_reply(7, 3, 250, 179, 0, 8, 0));
        assert_eq!(d.eq(), None);
        d.handle_input(REPORT_ID, &band_reply(7, 3, 250, 179, 0, 2, 0));
        assert!(d.eq().is_some());
    }

    #[test]
    fn the_eq_appears_once_every_band_of_the_selected_slot_is_read() {
        let mut d = driver(&DC04_ULTRA);
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 00 0A 00"));
        for band in 0..9 {
            assert!(d.handle_input(REPORT_ID, &flat_reply(9, band)).is_empty());
            assert_eq!(d.eq(), None);
        }
        assert_eq!(d.handle_input(REPORT_ID, &flat_reply(9, 9)), vec![Update::Eq]);
        assert_eq!(d.eq().unwrap().preset, Some(10));
    }

    #[test]
    fn eq_switch_turns_on_the_last_preset_or_custom_1() {
        let mut d = connected(&DC04_ULTRA);
        assert_eq!(d.set(EqEnabled, 0).unwrap(), vec![], "already off: nothing to send");
        // Nothing selected this session yet: Custom 1, then its bands after a pause.
        let on = d.set(EqEnabled, 1).unwrap();
        assert_eq!(on[0].packet.data(), padded("01 3F 08 11 20 01 08 02"));
        assert_eq!(on[0].settle_ms, 150);
        assert!(on[0].is_reply(REPORT_ID, &padded("00 3F 08 00 20 01 08 02")));
        assert_eq!(data(&on[1..]), (0..10).map(|b| padded(&format!("80 09 1F 07 {b:02X}"))).collect::<Vec<_>>());
        assert_eq!((d.value(EqEnabled), d.value(EqPreset)), (Some(1), Some(8)));
        assert_eq!(d.set(EqEnabled, 1).unwrap(), vec![], "already on");
        assert_eq!(only(d.set(EqEnabled, 0)), padded("01 3F 08 11 20 01 00 02"));
        assert_eq!(d.value(EqPreset), Some(8));
        // A preset read from the device comes back on.
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 03 02"));
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 00 02"));
        assert_eq!(only(d.set(EqEnabled, 1)), padded("01 3F 08 11 20 01 03 02"));
    }

    #[test]
    fn choosing_a_preset_writes_the_eq_index() {
        let mut d = connected(&DC04_ULTRA);
        // A built-in preset: the filter write alone.
        let rock = d.set(EqPreset, 3).unwrap();
        assert_eq!(data(&rock), vec![padded("01 3F 08 11 20 01 03 02")]);
        assert_eq!(rock[0].settle_ms, 0);
        assert_eq!(d.set(EqPreset, 3).unwrap(), vec![], "unchanged: the official app skips the write");
        // A custom slot: the write, a pause, then that slot's bands.
        let custom3 = d.set(EqPreset, 10).unwrap();
        assert_eq!(custom3[0].packet.data(), padded("01 3F 08 11 20 01 0A 02"));
        assert_eq!(custom3[0].settle_ms, 150);
        let reads: Vec<_> = custom3[1..].iter().map(|r| r.packet.data()[..5].to_vec()).collect();
        assert_eq!(reads, (0..10).map(|b| vec![0x80, 0x09, 0x1F, 0x09, b]).collect::<Vec<_>>());
        assert!(custom3[1..].iter().all(|r| r.reply.is_some()));
        // D18: the filter section's F2 stays 0.
        let mut d = connected(&D18);
        assert_eq!(d.set(EqPreset, 9).unwrap()[0].packet.data(), padded("01 3F 08 11 20 01 09 00"));
    }

    #[test]
    fn a_filter_write_acknowledgement_reports_the_eq_without_applying_it() {
        let mut d = connected(&DC04_ULTRA);
        d.set(EqPreset, 2).unwrap();
        // The values are the driver's own, not the acknowledgement's.
        assert_eq!(
            d.handle_input(REPORT_ID, &padded("00 3F 08 00 20 01 06 02")),
            vec![setting(DigitalFilter, 1), setting(Dre, 2), setting(EqEnabled, 1), setting(EqPreset, 2), Update::Eq]
        );
        assert_eq!(d.value(EqPreset), Some(2));
        // Acknowledgements of other sections report nothing.
        assert!(d.handle_input(REPORT_ID, &padded("00 3F 08 00 30 01 0A 01")).is_empty());
    }

    #[test]
    fn set_eq_writes_the_selected_custom_slot_like_the_official_app() {
        let mut d = connected(&DC04_ULTRA);
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 09 02"));
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand { freq_hz: 32.0, q: 0.7, gain_db: -3.5, filter: FilterType::LowShelf };
        eq.bands[5] = EqBand::peaking(1000.0, 1.41, 2.3);
        eq.preamp_db = -6.0;
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests.len(), 10 + 2 + 10);
        // Band 0 of slot 8 (Custom 2): bytes 5 to 26 zero, then 32 Hz, Q 0.7 × 256 = 179, −3.5 × 256 =
        // −896, low shelf, total −6.
        let mut band0 = padded("01 09 1F 08 00");
        band0[27..35].copy_from_slice(&hex("20 00 B3 00 80 FC 01 FA"));
        assert_eq!(requests[0].packet.data(), band0);
        // Band 5: 1000 Hz, 1.41 × 256 = 360.96 → 361, 2.3 × 256 = 588.8 → 589, peak.
        assert_eq!(requests[5].packet.data()[..5], hex("01 09 1F 08 05"));
        assert_eq!(requests[5].packet.data()[27..35], hex("E8 03 69 01 4D 02 02 FA"));
        assert!(requests[1..10].iter().all(|r| r.packet.data()[34] == 0xFA));
        // EQ done (band mask FF FF) and the save, then the slot's bands are read back.
        assert_eq!(requests[10].packet.data(), padded("01 0A 04 08 00 FF FF"));
        assert_eq!(requests[11].packet.data(), padded("01 01 04 00 00 02"));
        assert!(requests[..12].iter().all(|r| r.reply.is_none() && r.settle_ms == 0));
        let reads: Vec<_> = requests[12..].iter().map(|r| r.packet.data()[..5].to_vec()).collect();
        assert_eq!(reads, (0..10).map(|b| vec![0x80, 0x09, 0x1F, 0x08, b]).collect::<Vec<_>>());
        assert!(requests[12..].iter().all(|r| r.reply.is_some()));
    }

    #[test]
    fn set_eq_rounds_like_the_official_app() {
        let mut d = connected(&D18);
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 08 00"));
        let mut eq = d.eq().unwrap();
        // Values between the editor's steps are first rounded to them (gain 0.1, Q 0.01, 1 Hz, total
        // 1 dB), halves up as JavaScript does.
        eq.bands[1] = EqBand { freq_hz: 99.5, q: 0.705, gain_db: -0.05, filter: FilterType::HighPass };
        eq.preamp_db = -2.5;
        let requests = d.set_eq(&eq).unwrap();
        // 100 Hz, Q 0.71 × 256 = 181.76 → 182, gain −0.0 → 0, high pass, total −2.
        assert_eq!(requests[1].packet.data()[..5], hex("01 09 1F 07 01"));
        assert_eq!(requests[1].packet.data()[27..35], hex("64 00 B6 00 00 00 05 FE"));
        // The lowest gain and total gain: −24 × 256 = −6144 (`00 E8` little-endian), total −24 = `E8`.
        eq.bands[2].gain_db = -24.0;
        eq.preamp_db = -24.0;
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests[2].packet.data()[31..35], hex("00 E8 02 E8"));
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-896.5), -896.0);
    }

    #[test]
    fn set_eq_refuses_built_in_presets_eq_off_and_bad_values() {
        let mut d = connected(&DC04_ULTRA);
        let eq = HID64_EQ.default_eq();
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(m)) if m.contains("turn the EQ on")));
        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 07 02"));
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(m)) if m.contains("built-in")));
        assert_eq!(driver(&DC04_ULTRA).set_eq(&eq), Err(Error::EqNotReady));

        d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 01 08 02"));
        assert!(d.set_eq(&eq).is_ok());
        let bad = |change: fn(&mut Eq)| {
            let mut e = eq.clone();
            change(&mut e);
            e
        };
        for e in [
            bad(|e| e.bands[0].gain_db = 12.1),
            bad(|e| e.bands[0].gain_db = -24.1),
            bad(|e| e.bands[3].q = 0.09),
            bad(|e| e.bands[3].q = 10.01),
            bad(|e| e.bands[9].freq_hz = 20_001.0),
            bad(|e| e.bands[9].freq_hz = 19.0),
            bad(|e| e.preamp_db = 13.0),
            bad(|e| e.preamp_db = -25.0),
            bad(|e| e.bands[2].gain_db = f64::NAN),
            bad(|e| {
                e.bands.pop();
            }),
        ] {
            assert!(matches!(d.set_eq(&e), Err(Error::InvalidEq(_))), "{e:?}");
        }
        // The limits themselves are accepted.
        let edges = bad(|e| {
            e.bands[0] = EqBand { freq_hz: 20.0, q: 0.1, gain_db: -24.0, filter: FilterType::LowShelf };
            e.bands[9] = EqBand { freq_hz: 20_000.0, q: 10.0, gain_db: 12.0, filter: FilterType::HighShelf };
            e.preamp_db = 12.0;
        });
        let requests = d.set_eq(&edges).unwrap();
        assert_eq!(requests[0].packet.data()[27..35], hex("14 00 1A 00 00 E8 01 0C"));
        assert_eq!(requests[9].packet.data()[27..35], hex("20 4E 00 0A 00 0C 03 0C"));
    }

    #[test]
    fn eq_spec_follows_the_official_editor() {
        for model in [&DC04_ULTRA, &MACCHIATO, &D18] {
            let spec = model.eq.unwrap();
            assert_eq!(spec.bands, 10);
            assert_eq!((spec.freq_hz.min, spec.freq_hz.max, spec.freq_hz.step), (20.0, 20_000.0, 1.0));
            assert_eq!((spec.gain_db.min, spec.gain_db.max, spec.gain_db.step), (-24.0, 12.0, 0.1));
            assert_eq!((spec.q.min, spec.q.max, spec.q.step), (0.1, 10.0, 0.01));
            assert_eq!((spec.preamp_db.min, spec.preamp_db.max, spec.preamp_db.step), (-24.0, 12.0, 1.0));
            assert_eq!(spec.device_presets.as_ref().unwrap().editable, [8, 9, 10]);
            assert!(spec.presets.is_empty());
            // The editable presets are exactly the custom choices of `eq_preset`.
            let SettingKind::Choice(choices) = model.setting(EqPreset).unwrap().kind else { unreachable!() };
            let custom: Vec<_> =
                choices.iter().filter(|c| c.label.starts_with("Custom")).map(|c| c.value as u8).collect();
            assert_eq!(custom, [8, 9, 10]);
            assert_eq!(spec.default_bands, FLAT);
        }
    }

    /// Every setting has a place in the model's layout, and every setting in the layout is offered.
    #[test]
    fn settings_and_layouts_agree() {
        for (model, profile) in
            [(&DC04_ULTRA, &DC04_ULTRA_PROFILE), (&MACCHIATO, &MACCHIATO_PROFILE), (&D18, &D18_PROFILE)]
        {
            for spec in model.settings {
                let placed = matches!(spec.id, Volume | EqEnabled | EqPreset) || profile.locate(spec.id).is_some();
                assert!(placed, "{} / {}", model.id, spec.id.key());
            }
            for section in [Section::Filter, Section::Codec, Section::Screen, Section::Uac] {
                for field in profile.fields(section) {
                    if let Field::Setting(id, _) = field {
                        assert!(model.setting(*id).is_some(), "{} / {}", model.id, id.key());
                    }
                }
                assert!(profile.fields(section).len() <= MAX_FIELDS);
            }
            assert_eq!(profile.eq_index_field(), Some(1));
            // Every SettingId the model does not offer reads as unknown and cannot be written.
            let mut d = connected(model);
            for id in SettingId::ALL.into_iter().filter(|id| model.setting(*id).is_none()) {
                assert_eq!(d.value(id), None);
                assert_eq!(d.set(id, 0), Err(Error::Unsupported(id)));
            }
        }
    }

    /// Every frame is a 63-byte report 0x4B and one the official app sends for these models: section
    /// queries and writes with the app's commands, band queries and writes, EQ done and save. In
    /// particular never `01 FF`, nor a Kailish-only command such as power-off `01 3F 08 22 11`.
    #[test]
    fn every_frame_is_one_the_official_app_sends() {
        for model in [&DC04_ULTRA, &MACCHIATO, &D18] {
            let mut d = connected(model);
            let mut requests = d.init_requests();
            for spec in model.settings {
                let values: Vec<i32> = match spec.kind {
                    SettingKind::Range { min, max, .. } => vec![min, max],
                    SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                    SettingKind::Toggle => vec![1, 0],
                    SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                };
                for value in values {
                    requests.extend(d.set(spec.id, value).unwrap());
                }
            }
            d.handle_input(REPORT_ID, &padded("80 3F 08 59 20 00 08 00"));
            requests.extend(d.set_eq(&HID64_EQ.default_eq()).unwrap());
            for r in &requests {
                let b = r.packet.data();
                assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
                assert_eq!(b.len(), REPORT_LEN);
                let known = match (b[0], b[1], b[2]) {
                    (0x80, 0x3F, 0x08) => {
                        matches!(
                            (b[3], b[4]),
                            (0x58, 0xF0) | (0x42, 0x10) | (0x59, 0x20) | (0x60, 0x30) | (0x61, 0x40) | (0x63, 0x50)
                        ) && b[5..].iter().all(|&x| x == 0)
                    }
                    (0x01, 0x3F, 0x08) => {
                        matches!((b[3], b[4]), (0x01, 0x10) | (0x11, 0x20) | (0x19, 0x30) | (0x19, 0x40) | (0x21, 0x50))
                            && b[10..].iter().all(|&x| x == 0)
                    }
                    (0x80, 0x09, 0x1F) => (7..=9).contains(&b[3]) && b[4] < 10 && b[5..].iter().all(|&x| x == 0),
                    (0x01, 0x09, 0x1F) => (7..=9).contains(&b[3]) && b[4] < 10 && b[5..27].iter().all(|&x| x == 0),
                    (0x01, 0x0A, 0x04) => (7..=9).contains(&b[3]) && b[4..7] == [0x00, 0xFF, 0xFF],
                    (0x01, 0x01, 0x04) => b[3..6] == [0x00, 0x00, 0x02],
                    _ => false,
                };
                assert!(known && b[35..].iter().all(|&x| x == 0), "{}: {:02X?}", model.id, &b[..12]);
            }
        }
    }
}
