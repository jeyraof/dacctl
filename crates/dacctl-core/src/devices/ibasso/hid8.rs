//! iBasso HID8 protocol: DC-Tonfa and DC-Elite.
//!
//! Spec: `docs/protocols/ibasso/hid8.md`, `dc-tonfa.md`, `dc-elite.md`.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Tonfa,
    Elite,
}

impl Variant {
    fn model(self) -> &'static DeviceModel {
        match self {
            Variant::Tonfa => &DC_TONFA,
            Variant::Elite => &DC_ELITE,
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
            _ => return None,
        })
    }

    fn codec_query_cmd(self) -> u8 {
        match self {
            Variant::Tonfa => CMD_GET_CODEC,
            Variant::Elite => CMD_GET_CODEC_ELITE,
        }
    }

    fn init_requests(self) -> Vec<Request> {
        let mut out =
            vec![query(CMD_GET_FPGA_VERSION, CODE_FPGA_VERSION), query(CMD_GET_FILTER, Group::Filter.code(OP_QUERY))];
        match self {
            Variant::Tonfa => out.extend([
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

fn open_tonfa() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Tonfa))
}

fn open_elite() -> Box<dyn Driver> {
    Box::new(Hid8Driver::new(Variant::Elite))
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

    #[test]
    fn every_frame_has_the_inverted_code_byte() {
        for model in [&DC_TONFA, &DC_ELITE] {
            let mut d = model.open();
            let mut requests = d.init_requests();
            for g in [96, 97, 98, 89] {
                d.handle_input(0, &[g, 0, 0, 0, 0, 10, 0, 0]);
            }
            for spec in model.settings {
                let value = match spec.kind {
                    SettingKind::Range { min, .. } => min,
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
        for variant in [Variant::Tonfa, Variant::Elite] {
            let model = variant.model();
            for id in SettingId::ALL {
                assert_eq!(model.setting(id).is_some(), variant.slot(id).is_some(), "{} / {}", model.id, id.key());
            }
        }
    }
}
