//! iBasso HID8 protocol: DC-Tonfa, DC-Elite, DC07 Pro, DC07 Ultra and DC-Nunchaku.
//!
//! Spec: `docs/protocols/ibasso/hid8.md`, `dc-tonfa.md`, `dc-elite.md`, `dc07-pro.md`, `dc07-ultra.md`,
//! `dc-nunchaku.md`.
//!
//! Every frame is an 8-byte unnumbered HID output report:
//! `[cmd, code, !code, 0x00, f0, f1, f2, f3]`, where the high nibble of `code` selects a group of
//! four fields and the low nibble the operation (set, query, notify).
//! The volume set frame is the one exception: `[0x01, 0x10, 0xEF, v, v, 0, 0, 0]`.

use crate::driver::{Driver, Error, Update};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidId, Packet, ReplyMatch, Request};

use super::VENDOR_ID;

pub const PRODUCT_ID_DC_TONFA: u16 = 0x6011;
pub const PRODUCT_ID_DC_ELITE: u16 = 0xF0B5;
pub const PRODUCT_ID_DC07_PRO: u16 = 0xF0B7;
pub const PRODUCT_ID_DC07_ULTRA: u16 = 0xF124;
pub const PRODUCT_ID_DC_NUNCHAKU: u16 = 0xF0B9;

const FRAME_LEN: usize = 8;
const REPLY_TIMEOUT_MS: u32 = 500;
const QUERY_RETRIES: u8 = 1;
/// Raw balance value that means centre.
const BALANCE_CENTRE: i32 = 10;

// Command ids (byte 0).
const CMD_NOTIFY: u8 = 0x00;
const CMD_SET_VOLUME: u8 = 0x01;
const CMD_SET_FILTER: u8 = 0x11;
const CMD_SET_GROUP: u8 = 0x19;
const CMD_GET_VOLUME: u8 = 0x42;
const CMD_GET_FPGA_VERSION: u8 = 0x58;
const CMD_GET_FILTER: u8 = 0x59;
const CMD_GET_CODEC: u8 = 0x60;
const CMD_GET_SCREEN: u8 = 0x61;
const CMD_GET_CODEC_ELITE: u8 = 0x62;

// Operations (low nibble of byte 1).
const OP_SET: u8 = 0x0;
const OP_QUERY: u8 = 0x1;
const OP_NOTIFY: u8 = 0x2;
const CODE_FPGA_VERSION: u8 = 0xF1;

/// Field groups (high nibble of byte 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Volume = 0x10,
    Filter = 0x20,
    Codec = 0x30,
    Screen = 0x40,
}

impl Group {
    fn from_code(code: u8) -> Option<Group> {
        match code & 0xF0 {
            0x10 => Some(Group::Volume),
            0x20 => Some(Group::Filter),
            0x30 => Some(Group::Codec),
            0x40 => Some(Group::Screen),
            _ => None,
        }
    }

    fn code(self, op: u8) -> u8 {
        self as u8 | op
    }

    fn index(self) -> usize {
        ((self as usize) >> 4) - 1
    }

    fn set_cmd(self) -> u8 {
        match self {
            Group::Volume => CMD_SET_VOLUME,
            Group::Filter => CMD_SET_FILTER,
            Group::Codec | Group::Screen => CMD_SET_GROUP,
        }
    }
}

fn frame(cmd: u8, code: u8, fields: [u8; 4]) -> Vec<u8> {
    vec![cmd, code, !code, 0x00, fields[0], fields[1], fields[2], fields[3]]
}

fn query(cmd: u8, code: u8) -> Request {
    Request {
        packet: Packet::HidOutput { report_id: 0, data: frame(cmd, code, [0; 4]) },
        reply: Some(ReplyMatch::FirstByte(cmd)),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: QUERY_RETRIES,
        settle_ms: 0,
    }
}

fn command(data: Vec<u8>) -> Request {
    Request { packet: Packet::HidOutput { report_id: 0, data }, reply: None, timeout_ms: 0, retries: 0, settle_ms: 0 }
}

/// Where a setting lives on the wire.
#[derive(Debug, Clone, Copy)]
enum Slot {
    /// Volume group: both channels get the same value.
    Volume,
    /// One field of a group. Wire value = setting value + `offset`.
    Field { group: Group, index: usize, offset: i32 },
}

const fn field(group: Group, index: usize) -> Slot {
    Slot::Field { group, index, offset: 0 }
}

/// Slots shared by DC07 Pro, DC07 Ultra and DC-Nunchaku, which the official app drives with one common
/// controller (`docs/protocols/ibasso/dc07-pro.md`).
fn dc07_slot(id: SettingId) -> Option<Slot> {
    use SettingId::*;
    Some(match id {
        Volume => Slot::Volume,
        DigitalFilter => field(Group::Filter, 0),
        HpFilter => field(Group::Filter, 1),
        CoaxialOutput => field(Group::Codec, 0),
        Balance => Slot::Field { group: Group::Codec, index: 1, offset: BALANCE_CENTRE },
        Gain => field(Group::Codec, 2),
        ScreenRotation => field(Group::Screen, 0),
        ScreenOffKeyLock => field(Group::Screen, 1),
        ScreenTimeout => field(Group::Screen, 2),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Tonfa,
    Elite,
    Dc07Pro,
    Dc07Ultra,
    Nunchaku,
}

impl Variant {
    fn model(self) -> &'static DeviceModel {
        match self {
            Variant::Tonfa => &DC_TONFA,
            Variant::Elite => &DC_ELITE,
            Variant::Dc07Pro => &DC07_PRO,
            Variant::Dc07Ultra => &DC07_ULTRA,
            Variant::Nunchaku => &DC_NUNCHAKU,
        }
    }

    fn slot(self, id: SettingId) -> Option<Slot> {
        use SettingId::*;
        Some(match (self, id) {
            (Variant::Tonfa, Volume) => Slot::Volume,
            (Variant::Tonfa, DigitalFilter) => field(Group::Filter, 0),
            (Variant::Tonfa, CoaxialOutput) => field(Group::Codec, 0),
            (Variant::Tonfa, Balance) => Slot::Field { group: Group::Codec, index: 1, offset: BALANCE_CENTRE },
            (Variant::Tonfa, Gain) => field(Group::Codec, 2),
            (Variant::Tonfa, ScreenRotation) => field(Group::Screen, 0),
            (Variant::Tonfa, ScreenOffKeyLock) => field(Group::Screen, 1),
            (Variant::Tonfa, ScreenTimeout) => field(Group::Screen, 2),
            (Variant::Elite, DigitalFilter) => field(Group::Filter, 0),
            (Variant::Elite, DsdFilter) => field(Group::Filter, 1),
            (Variant::Elite, CoaxialOutput) => field(Group::Codec, 0),
            (Variant::Elite, PcmTrim) => field(Group::Codec, 1),
            (Variant::Elite, PcmDsdVolumeMatch) => field(Group::Codec, 2),
            // Elite codec field 3 ("key control") has no known meaning; it is only preserved.

            // DC07 Ultra filter field 3 (DRE) is not shown by the official app; it is only preserved.
            (Variant::Dc07Ultra, DacMode) => field(Group::Filter, 2),
            (Variant::Nunchaku, AmpMode) => field(Group::Screen, 3),
            (Variant::Dc07Pro | Variant::Dc07Ultra | Variant::Nunchaku, _) => return dc07_slot(id),
            _ => return None,
        })
    }

    fn codec_query_cmd(self) -> u8 {
        match self {
            Variant::Elite => CMD_GET_CODEC_ELITE,
            Variant::Tonfa | Variant::Dc07Pro | Variant::Dc07Ultra | Variant::Nunchaku => CMD_GET_CODEC,
        }
    }

    /// Which fields of a group's set frame carry the current value. The others are always written as `00`.
    ///
    /// The official app builds each set frame from the fields it knows for the model and writes `00` in
    /// the rest. The newer models follow it byte for byte. Tonfa and Elite keep every field as last
    /// reported, which was checked on real devices.
    fn kept_fields(self, group: Group) -> [bool; 4] {
        const ALL: [bool; 4] = [true; 4];
        const F0_F1: [bool; 4] = [true, true, false, false];
        const F0_F2: [bool; 4] = [true, true, true, false];
        match (self, group) {
            (Variant::Tonfa | Variant::Elite, _) | (_, Group::Volume) => ALL,
            (Variant::Dc07Pro | Variant::Nunchaku, Group::Filter) => F0_F1,
            // Filter, HP filter, DAC mode and DRE.
            (Variant::Dc07Ultra, Group::Filter) => ALL,
            (_, Group::Codec) => F0_F2,
            // Rotation, key lock, timeout and work mode.
            (Variant::Nunchaku, Group::Screen) => ALL,
            (_, Group::Screen) => F0_F2,
        }
    }

    fn init_requests(self) -> Vec<Request> {
        let mut out =
            vec![query(CMD_GET_FPGA_VERSION, CODE_FPGA_VERSION), query(CMD_GET_FILTER, Group::Filter.code(OP_QUERY))];
        match self {
            Variant::Tonfa | Variant::Dc07Pro | Variant::Dc07Ultra | Variant::Nunchaku => out.extend([
                query(CMD_GET_VOLUME, Group::Volume.code(OP_QUERY)),
                query(CMD_GET_CODEC, Group::Codec.code(OP_QUERY)),
                query(CMD_GET_SCREEN, Group::Screen.code(OP_QUERY)),
            ]),
            Variant::Elite => out.push(query(CMD_GET_CODEC_ELITE, Group::Codec.code(OP_QUERY))),
        }
        out
    }
}

/// Driver for the iBasso HID8 family.
#[derive(Debug)]
pub struct Hid8Driver {
    variant: Variant,
    volume: Option<u8>,
    groups: [Option<[u8; 4]>; 4],
    firmware: Option<String>,
}

impl Hid8Driver {
    fn new(variant: Variant) -> Self {
        Hid8Driver { variant, volume: None, groups: [None; 4], firmware: None }
    }

    /// Which group an input report carries, if any.
    fn classify(&self, cmd: u8, code: u8) -> Option<Group> {
        let op = code & 0x0F;
        match cmd {
            CMD_NOTIFY => Group::from_code(code).filter(|_| op == OP_NOTIFY),
            CMD_GET_VOLUME => Some(Group::Volume),
            CMD_GET_FILTER => Some(Group::Filter),
            CMD_GET_SCREEN => Some(Group::Screen),
            c if c == self.variant.codec_query_cmd() => Some(Group::Codec),
            // Echoes of set frames only repeat what was sent. Applying a late echo could roll a group
            // back past a newer write, so they are ignored.
            _ => None,
        }
    }

    fn updates_for(&self, group: Group) -> Vec<Update> {
        self.model()
            .settings
            .iter()
            .filter_map(|spec| match self.variant.slot(spec.id) {
                Some(Slot::Field { group: g, .. }) if g == group => {
                    self.value(spec.id).map(|value| Update::Setting { id: spec.id, value })
                }
                _ => None,
            })
            .collect()
    }
}

impl Driver for Hid8Driver {
    fn model(&self) -> &'static DeviceModel {
        self.variant.model()
    }

    fn init_requests(&self) -> Vec<Request> {
        self.variant.init_requests()
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != 0 || r.len() < FRAME_LEN {
            return Vec::new();
        }
        if r[0] == CMD_GET_FPGA_VERSION || (r[0] == CMD_NOTIFY && r[1] == CODE_FPGA_VERSION) {
            let version = format!("{}.{}.{:02X}", r[4], r[5], r[6]);
            self.firmware = Some(version.clone());
            return vec![Update::Firmware(version)];
        }
        match self.classify(r[0], r[1]) {
            Some(Group::Volume) if matches!(self.variant.slot(SettingId::Volume), Some(Slot::Volume)) => {
                self.volume = Some(r[4]);
                vec![Update::Setting { id: SettingId::Volume, value: r[4] as i32 }]
            }
            Some(Group::Volume) | None => Vec::new(),
            Some(group) => {
                self.groups[group.index()] = Some([r[4], r[5], r[6], r[7]]);
                self.updates_for(group)
            }
        }
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = self.model().setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        match self.variant.slot(id).ok_or(Error::Unsupported(id))? {
            Slot::Volume => {
                // Unlike group frames, the value starts at byte 3 (sent twice, as the vendor app does).
                let v = value as u8;
                let code = Group::Volume.code(OP_SET);
                self.volume = Some(v);
                Ok(vec![command(vec![CMD_SET_VOLUME, code, !code, v, v, 0, 0, 0])])
            }
            Slot::Field { group, index, offset } => {
                let mut fields = self.groups[group.index()].ok_or(Error::NotReady(id))?;
                fields[index] = (value + offset) as u8;
                for (field, kept) in fields.iter_mut().zip(self.variant.kept_fields(group)) {
                    if !kept {
                        *field = 0;
                    }
                }
                self.groups[group.index()] = Some(fields);
                Ok(vec![command(frame(group.set_cmd(), group.code(OP_SET), fields))])
            }
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match self.variant.slot(id)? {
            Slot::Volume => self.volume.map(i32::from),
            Slot::Field { group, index, offset } => self.groups[group.index()].map(|f| f[index] as i32 - offset),
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const GAIN_2: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const GAIN_3: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Mid"), choice(2, "high", "High")];

const TONFA_FILTERS: &[Choice] = &[
    choice(0, "phase_comp_fast", "Phase-compensated Fast (D1)"),
    choice(1, "phase_comp_slow", "Phase-compensated Slow (D2)"),
    choice(2, "low_latency_fast", "Low-latency Fast (D3)"),
    choice(3, "low_latency_slow", "Low-latency Slow (D4)"),
    choice(4, "nos", "NOS (D5)"),
];

const SCREEN_ROTATION: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "flipped", "Flipped 180°")];

const SCREEN_TIMEOUT: &[Choice] = &[
    choice(0, "10s", "10 seconds"),
    choice(1, "20s", "20 seconds"),
    choice(2, "30s", "30 seconds"),
    choice(3, "always_on", "Always on"),
];

// The vendor does not say what X4 and X6 change (dc07-ultra.md).
const DAC_MODE: &[Choice] = &[choice(0, "x4", "X4"), choice(1, "x6", "X6")];

const WORK_MODE: &[Choice] = &[choice(0, "tube", "Tube"), choice(1, "class_ab", "Class AB")];

const ELITE_FILTERS: &[Choice] = &[choice(0, "sharp", "Sharp Roll-off (D1)"), choice(1, "slow", "Slow Roll-off (D2)")];

const DSD_FILTERS: &[Choice] =
    &[choice(0, "dsd_low", "DSD Low"), choice(1, "dsd_mid", "DSD Mid"), choice(2, "dsd_high", "DSD High")];

// The vendor app also offers 3 (-3 dB). The device echoes that write but does not keep it: later queries
// report the previous value (dc-elite.md), so it is left out.
const PCM_TRIM: &[Choice] = &[choice(0, "0db", "0 dB"), choice(1, "-1db", "-1 dB"), choice(2, "-2db", "-2 dB")];

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const TONFA_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -10, max: 10, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_2)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(TONFA_FILTERS)),
    spec(SettingId::CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(SettingId::ScreenOffKeyLock, "Lock Volume Knob When Screen Off", SettingKind::Toggle),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
];

const ELITE_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(ELITE_FILTERS)),
    spec(SettingId::DsdFilter, "DSD Filter", SettingKind::Choice(DSD_FILTERS)),
    spec(SettingId::PcmTrim, "PCM Trim", SettingKind::Choice(PCM_TRIM)),
    spec(SettingId::PcmDsdVolumeMatch, "PCM/DSD Volume Match", SettingKind::Toggle),
    spec(SettingId::CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
];

const DC07_PRO_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -10, max: 10, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_3)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(TONFA_FILTERS)),
    spec(SettingId::HpFilter, "HP Filter", SettingKind::Toggle),
    spec(SettingId::CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(SettingId::ScreenOffKeyLock, "Lock Volume Knob When Screen Off", SettingKind::Toggle),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
];

const DC07_ULTRA_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -10, max: 10, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_3)),
    spec(SettingId::DacMode, "DAC Mode", SettingKind::Choice(DAC_MODE)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(TONFA_FILTERS)),
    spec(SettingId::HpFilter, "HP Filter", SettingKind::Toggle),
    spec(SettingId::CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(SettingId::ScreenOffKeyLock, "Lock Volume Knob When Screen Off", SettingKind::Toggle),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
];

const DC_NUNCHAKU_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -10, max: 10, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_2)),
    spec(SettingId::AmpMode, "Work Mode", SettingKind::Choice(WORK_MODE)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(TONFA_FILTERS)),
    spec(SettingId::HpFilter, "HP Filter", SettingKind::Toggle),
    spec(SettingId::CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(SettingId::ScreenOffKeyLock, "Lock Volume Knob When Screen Off", SettingKind::Toggle),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(SCREEN_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
];

fn open_tonfa() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Tonfa))
}

fn open_elite() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Elite))
}

fn open_dc07_pro() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Dc07Pro))
}

fn open_dc07_ultra() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Dc07Ultra))
}

fn open_nunchaku() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Nunchaku))
}

pub static DC_TONFA: DeviceModel = DeviceModel {
    id: "ibasso.dc-tonfa",
    vendor: "iBasso",
    name: "DC-Tonfa",
    verified: true,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DC_TONFA }],
    product_names: &["iBasso DC-Tonfa"],
    name_filters: &[],
    settings: TONFA_SETTINGS,
    eq: None,
    open: open_tonfa,
};

pub static DC_ELITE: DeviceModel = DeviceModel {
    id: "ibasso.dc-elite",
    vendor: "iBasso",
    name: "DC-Elite",
    verified: true,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DC_ELITE }],
    product_names: &["iBasso DC-Elite"],
    name_filters: &[],
    settings: ELITE_SETTINGS,
    eq: None,
    open: open_elite,
};

pub static DC07_PRO: DeviceModel = DeviceModel {
    id: "ibasso.dc07-pro",
    vendor: "iBasso",
    name: "DC07 Pro",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DC07_PRO }],
    product_names: &["iBasso DC07 Pro"],
    name_filters: &[],
    settings: DC07_PRO_SETTINGS,
    eq: None,
    open: open_dc07_pro,
};

pub static DC07_ULTRA: DeviceModel = DeviceModel {
    id: "ibasso.dc07-ultra",
    vendor: "iBasso",
    name: "DC07 Ultra",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DC07_ULTRA }],
    product_names: &["iBasso DC07 Ultra"],
    name_filters: &[],
    settings: DC07_ULTRA_SETTINGS,
    eq: None,
    open: open_dc07_ultra,
};

pub static DC_NUNCHAKU: DeviceModel = DeviceModel {
    id: "ibasso.dc-nunchaku",
    vendor: "iBasso",
    name: "DC-Nunchaku",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DC_NUNCHAKU }],
    product_names: &["iBasso DC-Nunchaku"],
    name_filters: &[],
    settings: DC_NUNCHAKU_SETTINGS,
    eq: None,
    open: open_nunchaku,
};

#[cfg(test)]
mod tests {
    use super::*;
    use SettingId::*;

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    fn only(requests: Result<Vec<Request>, Error>) -> Vec<u8> {
        let requests = requests.expect("set should succeed");
        assert_eq!(requests.len(), 1);
        assert!(requests[0].reply.is_none(), "set commands are fire-and-forget");
        requests[0].packet.data().to_vec()
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    // Expected frames below are copied from the official iBasso UAC Web APP.

    #[test]
    fn tonfa_init_matches_vendor_frames() {
        let d = DC_TONFA.open();
        assert_eq!(
            data(&d.init_requests()),
            vec![
                vec![88, 241, 14, 0, 0, 0, 0, 0],
                vec![89, 33, 222, 0, 0, 0, 0, 0],
                vec![66, 17, 238, 0, 0, 0, 0, 0],
                vec![96, 49, 206, 0, 0, 0, 0, 0],
                vec![97, 65, 190, 0, 0, 0, 0, 0],
            ]
        );
    }

    #[test]
    fn elite_init_matches_vendor_frames() {
        let d = DC_ELITE.open();
        assert_eq!(
            data(&d.init_requests()),
            vec![vec![88, 241, 14, 0, 0, 0, 0, 0], vec![89, 33, 222, 0, 0, 0, 0, 0], vec![98, 49, 206, 0, 0, 0, 0, 0]]
        );
    }

    #[test]
    fn queries_wait_for_the_echoed_command_id() {
        for req in DC_TONFA.open().init_requests() {
            let cmd = req.packet.data()[0];
            assert!(req.is_reply(0, &[cmd, 0, 0, 0, 0, 0, 0, 0]));
            assert!(!req.is_reply(0, &[cmd.wrapping_add(1), 0, 0, 0, 0, 0, 0, 0]));
            assert_eq!((req.timeout_ms, req.retries), (500, 1));
        }
    }

    #[test]
    fn tonfa_volume_needs_no_prior_state() {
        let mut d = DC_TONFA.open();
        assert_eq!(only(d.set(Volume, 37)), vec![1, 16, 239, 37, 37, 0, 0, 0]);
        assert_eq!(d.value(Volume), Some(37));
    }

    #[test]
    fn group_writes_wait_for_device_state() {
        let mut d = DC_TONFA.open();
        assert_eq!(d.set(Gain, 1), Err(Error::NotReady(Gain)));
        assert_eq!(d.set(ScreenTimeout, 3), Err(Error::NotReady(ScreenTimeout)));
    }

    #[test]
    fn tonfa_codec_group_preserves_other_fields() {
        let mut d = DC_TONFA.open();
        let updates = d.handle_input(0, &[96, 0, 0, 0, 1, 12, 0, 0]);
        assert_eq!(updates, vec![setting(Balance, 2), setting(Gain, 0), setting(CoaxialOutput, 1)]);
        assert_eq!(only(d.set(Gain, 1)), vec![25, 48, 207, 0, 1, 12, 1, 0]);
        assert_eq!(only(d.set(CoaxialOutput, 0)), vec![25, 48, 207, 0, 0, 12, 1, 0]);
    }

    #[test]
    fn tonfa_balance_is_signed_around_centre() {
        let mut d = DC_TONFA.open();
        d.handle_input(0, &[96, 0, 0, 0, 0, 10, 0, 0]);
        assert_eq!(d.value(Balance), Some(0));
        assert_eq!(only(d.set(Balance, -3)), vec![25, 48, 207, 0, 0, 7, 0, 0]);
        assert_eq!(only(d.set(Balance, 10)), vec![25, 48, 207, 0, 0, 20, 0, 0]);
        assert_eq!(d.set(Balance, 11), Err(Error::OutOfRange { id: Balance, value: 11 }));
    }

    #[test]
    fn tonfa_screen_group() {
        let mut d = DC_TONFA.open();
        d.handle_input(0, &[97, 0, 0, 0, 0, 0, 2, 0]);
        assert_eq!(only(d.set(ScreenTimeout, 3)), vec![25, 64, 191, 0, 0, 0, 3, 0]);
        assert_eq!(only(d.set(ScreenRotation, 1)), vec![25, 64, 191, 0, 1, 0, 3, 0]);
        assert_eq!(only(d.set(ScreenOffKeyLock, 1)), vec![25, 64, 191, 0, 1, 1, 3, 0]);
    }

    #[test]
    fn tonfa_filter_preserves_reserved_field() {
        let mut d = DC_TONFA.open();
        d.handle_input(0, &[89, 0, 0, 0, 0, 7, 0, 0]);
        assert_eq!(only(d.set(DigitalFilter, 4)), vec![17, 32, 223, 0, 4, 7, 0, 0]);
        assert_eq!(d.set(DigitalFilter, 5), Err(Error::OutOfRange { id: DigitalFilter, value: 5 }));
    }

    #[test]
    fn elite_codec_layout_and_hidden_field() {
        let mut d = DC_ELITE.open();
        let updates = d.handle_input(0, &[98, 0, 0, 0, 0, 0, 1, 1]);
        assert_eq!(updates, vec![setting(PcmTrim, 0), setting(PcmDsdVolumeMatch, 1), setting(CoaxialOutput, 0)]);
        // Field 3 (key control) is kept as reported.
        assert_eq!(only(d.set(PcmTrim, 2)), vec![25, 48, 207, 0, 0, 2, 1, 1]);
    }

    #[test]
    fn elite_filter_group() {
        let mut d = DC_ELITE.open();
        d.handle_input(0, &[89, 0, 0, 0, 0, 1, 0, 0]);
        assert_eq!(d.value(DsdFilter), Some(1));
        assert_eq!(only(d.set(DigitalFilter, 1)), vec![17, 32, 223, 0, 1, 1, 0, 0]);
        assert_eq!(only(d.set(DsdFilter, 2)), vec![17, 32, 223, 0, 1, 2, 0, 0]);
    }

    #[test]
    fn elite_ignores_the_tonfa_codec_reply() {
        let mut d = DC_ELITE.open();
        assert!(d.handle_input(0, &[96, 0, 0, 0, 1, 2, 1, 0]).is_empty());
        assert_eq!(d.set(PcmTrim, 1), Err(Error::NotReady(PcmTrim)));
    }

    #[test]
    fn elite_has_no_software_volume() {
        let mut d = DC_ELITE.open();
        assert_eq!(d.set(Volume, 10), Err(Error::Unsupported(Volume)));
        assert!(d.handle_input(0, &[66, 0, 0, 0, 50, 0, 0, 0]).is_empty());
        assert_eq!(d.value(Volume), None);
    }

    #[test]
    fn notify_reports_update_state() {
        let mut d = DC_TONFA.open();
        assert_eq!(d.handle_input(0, &[0, 0x12, 0, 0, 55, 0, 0, 0]), vec![setting(Volume, 55)]);
        assert_eq!(
            d.handle_input(0, &[0, 0x32, 0, 0, 1, 10, 1, 0]),
            vec![setting(Balance, 0), setting(Gain, 1), setting(CoaxialOutput, 1)]
        );
        // Low nibble must be the notify operation.
        assert!(d.handle_input(0, &[0, 0x31, 0, 0, 0, 0, 0, 0]).is_empty());
    }

    #[test]
    fn set_echoes_are_ignored() {
        // Echoes captured from real devices: Tonfa repeats the frame, Elite replaces CODE with 00 FF.
        let mut d = DC_TONFA.open();
        d.handle_input(0, &[0x60, 0x31, 0xCE, 0, 0, 10, 0, 0]);
        assert_eq!(only(d.set(Gain, 1)), vec![0x19, 0x30, 0xCF, 0, 0, 10, 1, 0]);
        assert_eq!(only(d.set(Balance, 3)), vec![0x19, 0x30, 0xCF, 0, 0, 13, 1, 0]);
        // A late echo of the gain write must not roll the balance back.
        assert!(d.handle_input(0, &[0x19, 0x30, 0xCF, 0, 0, 10, 1, 0]).is_empty());
        assert!(d.handle_input(0, &[0x01, 0x10, 0xEF, 0x29, 0x29, 0, 0, 0]).is_empty());
        assert_eq!((d.value(Balance), d.value(Gain), d.value(Volume)), (Some(3), Some(1), None));

        let mut d = DC_ELITE.open();
        d.handle_input(0, &[0x62, 0x00, 0xFF, 0, 0, 0, 1, 0]);
        assert!(d.handle_input(0, &[0x19, 0x00, 0xFF, 0, 0, 3, 1, 0]).is_empty());
        assert_eq!(d.value(PcmTrim), Some(0));
    }

    // Input reports below were captured from real devices with the dacctl web app (2026-12-06).

    #[test]
    fn real_tonfa_session() {
        let mut d = DC_TONFA.open();
        assert_eq!(
            d.handle_input(0, &[0x58, 0x00, 0xFF, 0, 0x03, 0x0E, 0x39, 0]),
            vec![Update::Firmware("3.14.39".into())]
        );
        d.handle_input(0, &[0x59, 0x21, 0xDE, 0, 0, 0, 0, 0]);
        assert_eq!(d.handle_input(0, &[0x42, 0x11, 0xEE, 0, 0x28, 0x28, 0, 0]), vec![setting(Volume, 40)]);
        d.handle_input(0, &[0x60, 0x31, 0xCE, 0, 0, 0x0A, 0, 0]);
        d.handle_input(0, &[0x61, 0x41, 0xBE, 0, 0, 1, 0, 0]);
        assert_eq!(d.value(ScreenOffKeyLock), Some(1));
        // Pressing the volume buttons on the device.
        assert_eq!(d.handle_input(0, &[0x00, 0x12, 0xED, 0, 0x27, 0x27, 0, 0]), vec![setting(Volume, 39)]);
        // Writes the device accepted.
        assert_eq!(only(d.set(Volume, 41)), vec![0x01, 0x10, 0xEF, 0x29, 0x29, 0, 0, 0]);
        assert_eq!(only(d.set(Balance, -10)), vec![0x19, 0x30, 0xCF, 0, 0, 0x00, 0, 0]);
        assert_eq!(only(d.set(Balance, 10)), vec![0x19, 0x30, 0xCF, 0, 0, 0x14, 0, 0]);
        assert_eq!(only(d.set(ScreenRotation, 1)), vec![0x19, 0x40, 0xBF, 0, 1, 1, 0, 0]);
        assert_eq!(only(d.set(ScreenRotation, 0)), vec![0x19, 0x40, 0xBF, 0, 0, 1, 0, 0]);
        assert_eq!(only(d.set(ScreenOffKeyLock, 0)), vec![0x19, 0x40, 0xBF, 0, 0, 0, 0, 0]);
        assert_eq!(only(d.set(ScreenOffKeyLock, 1)), vec![0x19, 0x40, 0xBF, 0, 0, 1, 0, 0]);
        assert_eq!(only(d.set(Balance, 0)), vec![0x19, 0x30, 0xCF, 0, 0, 0x0A, 0, 0]);
        assert_eq!(only(d.set(CoaxialOutput, 1)), vec![0x19, 0x30, 0xCF, 0, 1, 0x0A, 0, 0]);
        assert_eq!(only(d.set(CoaxialOutput, 0)), vec![0x19, 0x30, 0xCF, 0, 0, 0x0A, 0, 0]);
        // Switching the gain on the device.
        assert_eq!(
            d.handle_input(0, &[0x00, 0x32, 0xCD, 0, 0, 0x0A, 1, 0]),
            vec![setting(Balance, 0), setting(Gain, 1), setting(CoaxialOutput, 0)]
        );
    }

    #[test]
    fn real_elite_session() {
        let mut d = DC_ELITE.open();
        // Elite replies carry 00 FF instead of the query's CODE bytes.
        assert_eq!(
            d.handle_input(0, &[0x58, 0x00, 0xFF, 0, 0x10, 0x98, 0x73, 0]),
            vec![Update::Firmware("16.152.73".into())]
        );
        assert_eq!(
            d.handle_input(0, &[0x59, 0x00, 0xFF, 0, 0, 0, 0, 0]),
            vec![setting(DigitalFilter, 0), setting(DsdFilter, 0)]
        );
        assert_eq!(
            d.handle_input(0, &[0x62, 0x00, 0xFF, 0, 0, 0, 1, 0]),
            vec![setting(PcmTrim, 0), setting(PcmDsdVolumeMatch, 1), setting(CoaxialOutput, 0)]
        );
        // Writes the device accepted.
        assert_eq!(only(d.set(PcmTrim, 2)), vec![0x19, 0x30, 0xCF, 0, 0, 2, 1, 0]);
        assert_eq!(only(d.set(PcmTrim, 0)), vec![0x19, 0x30, 0xCF, 0, 0, 0, 1, 0]);
        // -3 dB is not kept by the device.
        assert_eq!(d.set(PcmTrim, 3), Err(Error::OutOfRange { id: PcmTrim, value: 3 }));
        assert_eq!(only(d.set(DsdFilter, 2)), vec![0x11, 0x20, 0xDF, 0, 0, 2, 0, 0]);
        assert_eq!(only(d.set(DsdFilter, 0)), vec![0x11, 0x20, 0xDF, 0, 0, 0, 0, 0]);
        assert_eq!(only(d.set(DigitalFilter, 1)), vec![0x11, 0x20, 0xDF, 0, 1, 0, 0, 0]);
        assert_eq!(only(d.set(PcmDsdVolumeMatch, 0)), vec![0x19, 0x30, 0xCF, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn firmware_version_format() {
        let mut d = DC_ELITE.open();
        assert_eq!(d.handle_input(0, &[88, 0, 0, 0, 1, 3, 0x0A, 0]), vec![Update::Firmware("1.3.0A".into())]);
        assert_eq!(d.firmware(), Some("1.3.0A"));
    }

    #[test]
    fn short_reports_are_ignored() {
        let mut d = DC_TONFA.open();
        assert!(d.handle_input(0, &[96, 0, 0, 0, 1]).is_empty());
        assert!(d.handle_input(0, &[]).is_empty());
        // Numbered reports are not HID8 frames.
        assert!(d.handle_input(3, &[96, 0, 0, 0, 1, 2, 0, 0]).is_empty());
    }

    // DC07 Pro, DC07 Ultra and DC-Nunchaku (Unverified): expected frames follow the official iBasso UAC web
    // app (https://ibasso.com/uac/, bundle assets/index-CGS7YA-J.js, downloaded 2026-12-06). Not yet checked
    // on hardware. The reply bytes 1..3 of these models are unknown, so the inputs use both forms seen on
    // Tonfa (echoed CODE ~CODE) and Elite (00 FF); replies are matched on byte 0 only.

    const NEWER: [&DeviceModel; 3] = [&DC07_PRO, &DC07_ULTRA, &DC_NUNCHAKU];

    #[test]
    fn newer_models_init_matches_vendor_frames() {
        for model in NEWER {
            let requests = model.open().init_requests();
            assert_eq!(
                data(&requests),
                vec![
                    vec![0x58, 0xF1, 0x0E, 0, 0, 0, 0, 0],
                    vec![0x59, 0x21, 0xDE, 0, 0, 0, 0, 0],
                    vec![0x42, 0x11, 0xEE, 0, 0, 0, 0, 0],
                    vec![0x60, 0x31, 0xCE, 0, 0, 0, 0, 0],
                    vec![0x61, 0x41, 0xBE, 0, 0, 0, 0, 0],
                ],
                "{}",
                model.id
            );
            for req in requests {
                let cmd = req.packet.data()[0];
                assert!(req.is_reply(0, &[cmd, 0x00, 0xFF, 0, 0, 0, 0, 0]));
                assert!(!req.is_reply(0, &[cmd.wrapping_add(1), 0, 0, 0, 0, 0, 0, 0]));
                assert_eq!((req.timeout_ms, req.retries), (500, 1));
            }
        }
    }

    #[test]
    fn newer_models_are_unverified_and_found_by_their_ids() {
        let ids: Vec<_> = NEWER.iter().map(|m| (m.id, m.hid_ids[0].product_id, m.product_names[0])).collect();
        assert_eq!(
            ids,
            vec![
                ("ibasso.dc07-pro", 0xF0B7, "iBasso DC07 Pro"),
                ("ibasso.dc07-ultra", 0xF124, "iBasso DC07 Ultra"),
                ("ibasso.dc-nunchaku", 0xF0B9, "iBasso DC-Nunchaku"),
            ]
        );
        for model in NEWER {
            assert!(!model.verified, "{}", model.id);
            assert_eq!(model.hid_ids[0].vendor_id, 0x2FC6);
        }
    }

    #[test]
    fn newer_models_volume_needs_no_prior_state() {
        for model in NEWER {
            let mut d = model.open();
            assert_eq!(only(d.set(Volume, 100)), vec![0x01, 0x10, 0xEF, 100, 100, 0, 0, 0]);
            assert_eq!(only(d.set(Volume, 0)), vec![0x01, 0x10, 0xEF, 0, 0, 0, 0, 0]);
            assert_eq!(d.set(Volume, 101), Err(Error::OutOfRange { id: Volume, value: 101 }));
            assert_eq!(d.handle_input(0, &[0x42, 0x11, 0xEE, 0, 0x28, 0x28, 0, 0]), vec![setting(Volume, 40)]);
        }
    }

    #[test]
    fn newer_models_group_writes_wait_for_device_state() {
        for model in NEWER {
            let mut d = model.open();
            for spec in model.settings.iter().filter(|s| s.id != Volume) {
                assert_eq!(d.set(spec.id, 0), Err(Error::NotReady(spec.id)), "{} / {}", model.id, spec.id.key());
            }
        }
    }

    #[test]
    fn dc07_pro_codec_writes_zero_in_field_3() {
        let mut d = DC07_PRO.open();
        assert_eq!(
            d.handle_input(0, &[0x60, 0x31, 0xCE, 0, 0x01, 0x0C, 0x02, 0x05]),
            vec![setting(Balance, 2), setting(Gain, 2), setting(CoaxialOutput, 1)]
        );
        assert_eq!(only(d.set(Gain, 1)), vec![0x19, 0x30, 0xCF, 0, 0x01, 0x0C, 0x01, 0x00]);
        assert_eq!(only(d.set(Balance, -10)), vec![0x19, 0x30, 0xCF, 0, 0x01, 0x00, 0x01, 0x00]);
        assert_eq!(only(d.set(CoaxialOutput, 0)), vec![0x19, 0x30, 0xCF, 0, 0x00, 0x00, 0x01, 0x00]);
        assert_eq!(d.set(Gain, 3), Err(Error::OutOfRange { id: Gain, value: 3 }));
    }

    #[test]
    fn dc07_pro_filter_writes_zero_in_fields_2_and_3() {
        let mut d = DC07_PRO.open();
        assert_eq!(
            d.handle_input(0, &[0x59, 0x00, 0xFF, 0, 0x02, 0x01, 0x07, 0x07]),
            vec![setting(DigitalFilter, 2), setting(HpFilter, 1)]
        );
        assert_eq!(only(d.set(DigitalFilter, 4)), vec![0x11, 0x20, 0xDF, 0, 0x04, 0x01, 0x00, 0x00]);
        assert_eq!(only(d.set(HpFilter, 0)), vec![0x11, 0x20, 0xDF, 0, 0x04, 0x00, 0x00, 0x00]);
        assert_eq!(d.set(DigitalFilter, 5), Err(Error::OutOfRange { id: DigitalFilter, value: 5 }));
    }

    #[test]
    fn dc07_pro_screen_group() {
        let mut d = DC07_PRO.open();
        assert_eq!(
            d.handle_input(0, &[0x61, 0x41, 0xBE, 0, 0x01, 0x00, 0x02, 0x09]),
            vec![setting(ScreenOffKeyLock, 0), setting(ScreenRotation, 1), setting(ScreenTimeout, 2)]
        );
        assert_eq!(only(d.set(ScreenRotation, 0)), vec![0x19, 0x40, 0xBF, 0, 0x00, 0x00, 0x02, 0x00]);
        // The wire value is the raw field: 1 locks the knob (the app's toggle shows this as off).
        assert_eq!(only(d.set(ScreenOffKeyLock, 1)), vec![0x19, 0x40, 0xBF, 0, 0x00, 0x01, 0x02, 0x00]);
        assert_eq!(only(d.set(ScreenTimeout, 3)), vec![0x19, 0x40, 0xBF, 0, 0x00, 0x01, 0x03, 0x00]);
    }

    #[test]
    fn dc07_pro_has_no_dac_mode_work_mode_or_dre() {
        let mut d = DC07_PRO.open();
        d.handle_input(0, &[0x59, 0x00, 0xFF, 0, 0, 0, 0, 0]);
        d.handle_input(0, &[0x61, 0x00, 0xFF, 0, 0, 0, 0, 0]);
        for id in [DacMode, AmpMode, Dre, DsdFilter, PcmTrim] {
            assert_eq!(d.set(id, 0), Err(Error::Unsupported(id)));
        }
    }

    #[test]
    fn dc07_ultra_filter_keeps_dac_mode_and_dre() {
        let mut d = DC07_ULTRA.open();
        assert_eq!(
            d.handle_input(0, &[0x59, 0x21, 0xDE, 0, 0x01, 0x00, 0x01, 0x02]),
            vec![setting(DacMode, 1), setting(DigitalFilter, 1), setting(HpFilter, 0)]
        );
        assert_eq!(only(d.set(HpFilter, 1)), vec![0x11, 0x20, 0xDF, 0, 0x01, 0x01, 0x01, 0x02]);
        assert_eq!(only(d.set(DacMode, 0)), vec![0x11, 0x20, 0xDF, 0, 0x01, 0x01, 0x00, 0x02]);
        assert_eq!(only(d.set(DigitalFilter, 3)), vec![0x11, 0x20, 0xDF, 0, 0x03, 0x01, 0x00, 0x02]);
        assert_eq!(d.set(DacMode, 2), Err(Error::OutOfRange { id: DacMode, value: 2 }));
        // DRE is not shown by the official app: it is kept but cannot be set.
        assert_eq!(d.set(Dre, 0), Err(Error::Unsupported(Dre)));
    }

    #[test]
    fn dc07_ultra_codec_and_screen_write_zero_in_field_3() {
        let mut d = DC07_ULTRA.open();
        d.handle_input(0, &[0x60, 0x00, 0xFF, 0, 0x00, 0x0A, 0x00, 0x03]);
        assert_eq!(only(d.set(Gain, 2)), vec![0x19, 0x30, 0xCF, 0, 0x00, 0x0A, 0x02, 0x00]);
        d.handle_input(0, &[0x61, 0x00, 0xFF, 0, 0x00, 0x01, 0x00, 0x04]);
        assert_eq!(only(d.set(ScreenOffKeyLock, 0)), vec![0x19, 0x40, 0xBF, 0, 0x00, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn nunchaku_screen_keeps_work_mode() {
        let mut d = DC_NUNCHAKU.open();
        assert_eq!(
            d.handle_input(0, &[0x61, 0x41, 0xBE, 0, 0x00, 0x01, 0x02, 0x01]),
            vec![
                setting(AmpMode, 1),
                setting(ScreenOffKeyLock, 1),
                setting(ScreenRotation, 0),
                setting(ScreenTimeout, 2)
            ]
        );
        assert_eq!(only(d.set(ScreenTimeout, 3)), vec![0x19, 0x40, 0xBF, 0, 0x00, 0x01, 0x03, 0x01]);
        assert_eq!(only(d.set(AmpMode, 0)), vec![0x19, 0x40, 0xBF, 0, 0x00, 0x01, 0x03, 0x00]);
        assert_eq!(only(d.set(ScreenRotation, 1)), vec![0x19, 0x40, 0xBF, 0, 0x01, 0x01, 0x03, 0x00]);
        assert_eq!(d.set(AmpMode, 2), Err(Error::OutOfRange { id: AmpMode, value: 2 }));
    }

    #[test]
    fn nunchaku_filter_and_codec() {
        let mut d = DC_NUNCHAKU.open();
        d.handle_input(0, &[0x59, 0x00, 0xFF, 0, 0x00, 0x01, 0x05, 0x06]);
        assert_eq!(only(d.set(DigitalFilter, 1)), vec![0x11, 0x20, 0xDF, 0, 0x01, 0x01, 0x00, 0x00]);
        assert_eq!(
            d.handle_input(0, &[0x60, 0x00, 0xFF, 0, 0x00, 0x0A, 0x01, 0x02]),
            vec![setting(Balance, 0), setting(Gain, 1), setting(CoaxialOutput, 0)]
        );
        assert_eq!(only(d.set(Gain, 0)), vec![0x19, 0x30, 0xCF, 0, 0x00, 0x0A, 0x00, 0x00]);
        // Two gain levels only.
        assert_eq!(d.set(Gain, 2), Err(Error::OutOfRange { id: Gain, value: 2 }));
        assert_eq!(d.set(DacMode, 0), Err(Error::Unsupported(DacMode)));
    }

    #[test]
    fn newer_models_read_notify_reports_with_their_layout() {
        let mut d = DC07_ULTRA.open();
        assert_eq!(d.handle_input(0, &[0x00, 0x12, 0xED, 0, 0x21, 0x21, 0, 0]), vec![setting(Volume, 33)]);
        assert_eq!(
            d.handle_input(0, &[0x00, 0x22, 0xDD, 0, 0x04, 0x01, 0x01, 0x00]),
            vec![setting(DacMode, 1), setting(DigitalFilter, 4), setting(HpFilter, 1)]
        );
        let mut d = DC_NUNCHAKU.open();
        assert_eq!(
            d.handle_input(0, &[0x00, 0x42, 0xBD, 0, 0x01, 0x00, 0x03, 0x00]),
            vec![
                setting(AmpMode, 0),
                setting(ScreenOffKeyLock, 0),
                setting(ScreenRotation, 1),
                setting(ScreenTimeout, 3)
            ]
        );
    }

    #[test]
    fn newer_models_ignore_set_echoes() {
        let mut d = DC07_PRO.open();
        d.handle_input(0, &[0x60, 0x31, 0xCE, 0, 0x00, 0x0A, 0x00, 0x00]);
        only(d.set(Gain, 2));
        only(d.set(Balance, 5));
        assert!(d.handle_input(0, &[0x19, 0x30, 0xCF, 0, 0x00, 0x0A, 0x02, 0x00]).is_empty());
        assert!(d.handle_input(0, &[0x19, 0x00, 0xFF, 0, 0x00, 0x0A, 0x02, 0x00]).is_empty());
        assert_eq!((d.value(Balance), d.value(Gain)), (Some(5), Some(2)));
    }

    /// Every write of the newer models carries exactly the fields the official app writes for the model,
    /// and zeros elsewhere, whatever the device reported.
    #[test]
    fn newer_models_write_zero_where_the_app_does() {
        // (model, kept fields of Filter, Codec, Screen)
        let rules: [(&DeviceModel, [[bool; 4]; 3]); 3] = [
            (&DC07_PRO, [[true, true, false, false], [true, true, true, false], [true, true, true, false]]),
            (&DC07_ULTRA, [[true, true, true, true], [true, true, true, false], [true, true, true, false]]),
            (&DC_NUNCHAKU, [[true, true, false, false], [true, true, true, false], [true, true, true, true]]),
        ];
        for (model, kept) in rules {
            for spec in model.settings {
                let mut d = model.open();
                for cmd in [0x59, 0x60, 0x61] {
                    d.handle_input(0, &[cmd, 0x00, 0xFF, 0, 0x01, 0x0A, 0x01, 0x01]);
                }
                let value = match spec.kind {
                    SettingKind::Range { min, .. } => min,
                    SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                    SettingKind::Toggle => 0,
                    SettingKind::Choice(c) => c[0].value,
                };
                let b = only(d.set(spec.id, value));
                let group = match (b[0], b[1]) {
                    (0x01, 0x10) => continue,
                    (0x11, 0x20) => 0,
                    (0x19, 0x30) => 1,
                    (0x19, 0x40) => 2,
                    _ => panic!("{}: unexpected frame {b:02X?}", model.id),
                };
                for (i, &k) in kept[group].iter().enumerate() {
                    if !k {
                        assert_eq!(b[4 + i], 0, "{} / {}: frame {b:02X?}", model.id, spec.id.key());
                    }
                }
            }
        }
    }

    #[test]
    fn every_frame_has_the_inverted_code_byte() {
        for model in [&DC_TONFA, &DC_ELITE, &DC07_PRO, &DC07_ULTRA, &DC_NUNCHAKU] {
            let mut d = model.open();
            let mut requests = d.init_requests();
            for g in [96, 97, 98, 89] {
                d.handle_input(0, &[g, 0, 0, 0, 0, 10, 0, 0]);
            }
            for spec in model.settings {
                let value = match spec.kind {
                    SettingKind::Range { min, .. } => min,
                    SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                    SettingKind::Toggle => 1,
                    SettingKind::Choice(c) => c[0].value,
                };
                requests.extend(d.set(spec.id, value).expect("all groups are known"));
            }
            for r in &requests {
                let b = r.packet.data();
                assert_eq!(b.len(), FRAME_LEN);
                assert_eq!(b[2], !b[1], "frame {b:02X?}");
                if b[0] != CMD_SET_VOLUME {
                    assert_eq!(b[3], 0, "frame {b:02X?}");
                }
            }
        }
    }

    #[test]
    fn settings_and_slots_agree() {
        for variant in [Variant::Tonfa, Variant::Elite, Variant::Dc07Pro, Variant::Dc07Ultra, Variant::Nunchaku] {
            let model = variant.model();
            for id in SettingId::ALL {
                assert_eq!(model.setting(id).is_some(), variant.slot(id).is_some(), "{} / {}", model.id, id.key());
            }
        }
    }
}
