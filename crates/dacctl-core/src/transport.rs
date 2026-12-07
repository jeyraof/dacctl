/// USB HID vendor and product id pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HidId {
    pub vendor_id: u16,
    pub product_id: u16,
}

/// A device filter for HID pickers (WebHID `requestDevice`) and for identifying devices by product
/// string: one vendor, and one of its products unless `product_id` is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HidFilter {
    pub vendor_id: u16,
    /// `None` accepts every product of the vendor.
    pub product_id: Option<u16>,
}

impl HidFilter {
    /// Every product of a vendor.
    pub const fn vendor(vendor_id: u16) -> HidFilter {
        HidFilter { vendor_id, product_id: None }
    }

    /// One product.
    pub const fn product(vendor_id: u16, product_id: u16) -> HidFilter {
        HidFilter { vendor_id, product_id: Some(product_id) }
    }

    pub fn matches(&self, vendor_id: u16, product_id: u16) -> bool {
        self.vendor_id == vendor_id && self.product_id.is_none_or(|p| p == product_id)
    }
}

/// What a platform knows about a HID device before opening a driver for it.
#[derive(Debug, Clone, Copy)]
pub struct HidDeviceInfo<'a> {
    pub vendor_id: u16,
    pub product_id: u16,
    pub product_name: &'a str,
}

/// Bytes to send to the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    /// HID output report. `report_id` 0 means the device uses unnumbered reports.
    ///
    /// WebHID: `device.sendReport(report_id, data)`.
    /// hidapi, Linux hidraw, Windows `WriteFile`: write [`Packet::hid_native_bytes`].
    HidOutput { report_id: u8, data: Vec<u8> },
    /// HID output report that the platform zero-pads to the device's length for this output report when
    /// `data` is shorter. The length comes from the report descriptor: the sum of report size × report
    /// count over the report's output items, in bits, rounded up to bytes. Sent unpadded when the
    /// descriptor gives no length. For devices whose official app pads this way while the length
    /// differs between models (FiiO).
    ///
    /// WebHID: `device.sendReport(report_id, padded data)`. Native APIs pad the same way.
    HidOutputPadded { report_id: u8, data: Vec<u8> },
}

impl Packet {
    pub fn report_id(&self) -> u8 {
        match self {
            Packet::HidOutput { report_id, .. } | Packet::HidOutputPadded { report_id, .. } => *report_id,
        }
    }

    /// Report payload, without any report id prefix, and before the platform pads it
    /// ([`Packet::HidOutputPadded`]).
    pub fn data(&self) -> &[u8] {
        match self {
            Packet::HidOutput { data, .. } | Packet::HidOutputPadded { data, .. } => data,
        }
    }

    /// Whether the platform pads the data to the device's output report length.
    pub fn pads_to_report_size(&self) -> bool {
        matches!(self, Packet::HidOutputPadded { .. })
    }

    /// Buffer for native HID APIs, which expect the report id (0 for unnumbered) as the first byte.
    /// [`Packet::HidOutputPadded`] data is not padded here.
    pub fn hid_native_bytes(&self) -> Vec<u8> {
        let data = self.data();
        let mut out = Vec::with_capacity(data.len() + 1);
        out.push(self.report_id());
        out.extend_from_slice(data);
        out
    }
}

/// How to recognise the reply to a request among incoming input reports, or, for
/// [`ReplyMatch::Feature`], in a feature report the platform reads after sending.
///
/// Input reports are passed with their report id (0 for unnumbered reports) and without a report id
/// prefix in the data, the way WebHID and hidapi deliver them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyMatch {
    /// An unnumbered report whose first byte is this value.
    FirstByte(u8),
    /// A report with this id that has every listed `(offset, value)` byte.
    Bytes { report_id: u8, bytes: Vec<(usize, u8)> },
    /// A report with any id that has every listed `(offset, value)` byte. For protocols whose replies
    /// are recognised by content alone (FiiO HID).
    Content { bytes: Vec<(usize, u8)> },
    /// For devices that answer in a feature report (Fosi Audio): after sending, the platform reads feature
    /// report `report_id` (WebHID `receiveFeatureReport`, a HID GET_REPORT request) and takes it as the
    /// reply when it has every listed `(offset, value)` byte. Until one does, it reads again within
    /// [`Request::timeout_ms`]. Every report read goes to [`crate::Driver::handle_input`] with `report_id`,
    /// like an input report, after [`ReplyMatch::feature_data`] has dropped the report id prefix.
    Feature { report_id: u8, bytes: Vec<(usize, u8)> },
    /// A reply the device may leave out: the platform waits for it up to [`Request::timeout_ms`] as for any other,
    /// and when none comes it logs that and goes on instead of failing (the TOPPING E50 II's official app does so
    /// after a write whose echo does not come). The driver sees what came in
    /// [`crate::Driver::take_requests`], called after the request as always.
    Optional(Box<ReplyMatch>),
}

fn has_bytes(report: &[u8], bytes: &[(usize, u8)]) -> bool {
    bytes.iter().all(|&(offset, value)| report.get(offset) == Some(&value))
}

impl ReplyMatch {
    pub fn matches(&self, report_id: u8, report: &[u8]) -> bool {
        match self {
            ReplyMatch::FirstByte(b) => report_id == 0 && report.first() == Some(b),
            ReplyMatch::Bytes { report_id: id, bytes } | ReplyMatch::Feature { report_id: id, bytes } => {
                *id == report_id && has_bytes(report, bytes)
            }
            ReplyMatch::Content { bytes } => has_bytes(report, bytes),
            ReplyMatch::Optional(reply) => reply.matches(report_id, report),
        }
    }

    /// Whether the device may leave the reply out ([`ReplyMatch::Optional`]).
    pub fn is_optional(&self) -> bool {
        matches!(self, ReplyMatch::Optional(_))
    }

    /// The feature report to read for the reply ([`ReplyMatch::Feature`]).
    pub fn feature_report_id(&self) -> Option<u8> {
        match self {
            ReplyMatch::Feature { report_id, .. } => Some(*report_id),
            _ => None,
        }
    }

    /// Feature report data as the platform read it, without the report id prefix. WebHID in Chrome, like
    /// hidapi, returns a numbered feature report with its id as the first byte, but not every platform
    /// does: the first byte is dropped when it is the report id, unless only the data with it is a reply.
    /// Unnumbered reports (`report_id` 0) are returned as they are.
    pub fn feature_data<'a>(&self, report_id: u8, data: &'a [u8]) -> &'a [u8] {
        match data.split_first() {
            Some((&first, rest)) if report_id != 0 && first == report_id => {
                if self.matches(report_id, data) && !self.matches(report_id, rest) { data } else { rest }
            }
            _ => data,
        }
    }
}

/// One packet to send, and whether to wait for a reply to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub packet: Packet,
    /// `None` for fire-and-forget commands.
    pub reply: Option<ReplyMatch>,
    /// How long to wait for the reply before resending or giving up.
    pub timeout_ms: u32,
    /// How many times to resend when no reply arrives in time.
    pub retries: u8,
    /// How long to wait after this request (once sent, or once its reply arrived) before sending the
    /// next one. Some devices drop frames that arrive too close together.
    pub settle_ms: u32,
}

impl Request {
    pub fn is_reply(&self, report_id: u8, report: &[u8]) -> bool {
        self.reply.as_ref().is_some_and(|m| m.matches(report_id, report))
    }

    /// Whether the platform goes on when the reply does not come ([`ReplyMatch::Optional`]).
    pub fn reply_optional(&self) -> bool {
        self.reply.as_ref().is_some_and(ReplyMatch::is_optional)
    }

    /// The feature report the platform reads for the reply ([`ReplyMatch::Feature`]); `None` when the
    /// reply is an input report or there is none.
    pub fn feature_report_id(&self) -> Option<u8> {
        self.reply.as_ref().and_then(ReplyMatch::feature_report_id)
    }

    /// Feature report data read for this request's reply, without the report id prefix
    /// ([`ReplyMatch::feature_data`]). Data of requests without a feature reply is returned as it is.
    pub fn feature_data<'a>(&self, report_id: u8, data: &'a [u8]) -> &'a [u8] {
        match &self.reply {
            Some(m @ ReplyMatch::Feature { .. }) => m.feature_data(report_id, data),
            _ => data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_bytes_prefix_the_report_id() {
        let p = Packet::HidOutput { report_id: 0, data: vec![1, 2, 3] };
        assert_eq!(p.hid_native_bytes(), vec![0, 1, 2, 3]);
        assert_eq!(p.data(), &[1, 2, 3]);
        assert!(!p.pads_to_report_size());
        let p = Packet::HidOutputPadded { report_id: 7, data: vec![1, 2] };
        assert_eq!((p.report_id(), p.data(), p.hid_native_bytes()), (7, &[1, 2][..], vec![7, 1, 2]));
        assert!(p.pads_to_report_size());
    }

    #[test]
    fn filters_match_a_vendor_or_one_product() {
        assert!(HidFilter::vendor(0x2972).matches(0x2972, 0x1234));
        assert!(!HidFilter::vendor(0x2972).matches(0x2973, 0x1234));
        assert!(HidFilter::product(0x3302, 0x3BC0).matches(0x3302, 0x3BC0));
        assert!(!HidFilter::product(0x3302, 0x3BC0).matches(0x3302, 0x3BC1));
    }

    #[test]
    fn fire_and_forget_requests_accept_no_reply() {
        let r = Request {
            packet: Packet::HidOutput { report_id: 0, data: vec![1] },
            reply: None,
            timeout_ms: 0,
            retries: 0,
            settle_ms: 0,
        };
        assert!(!r.is_reply(0, &[1]));
    }

    #[test]
    fn first_byte_matches_unnumbered_reports_only() {
        let m = ReplyMatch::FirstByte(0x58);
        assert!(m.matches(0, &[0x58, 0]));
        assert!(!m.matches(0x4B, &[0x58, 0]));
        assert!(!m.matches(0, &[]));
    }

    #[test]
    fn byte_match_checks_report_id_and_offsets() {
        let m = ReplyMatch::Bytes { report_id: 0x4B, bytes: vec![(0, 0x80), (1, 0x09), (4, 3)] };
        assert!(m.matches(0x4B, &[0x80, 0x09, 0, 0, 3, 0]));
        assert!(!m.matches(0x4B, &[0x80, 0x09, 0, 0, 2, 0]));
        assert!(!m.matches(0x01, &[0x80, 0x09, 0, 0, 3, 0]));
        assert!(!m.matches(0x4B, &[0x80, 0x09]));
    }

    #[test]
    fn feature_match_checks_report_id_and_offsets_and_names_the_report_to_read() {
        let m = ReplyMatch::Feature { report_id: 1, bytes: vec![(0, 0x77), (1, 0x94)] };
        assert!(m.matches(1, &[0x77, 0x94, 30]));
        assert!(!m.matches(2, &[0x77, 0x94, 30]));
        assert!(!m.matches(1, &[0x77, 0x93, 30]));
        assert_eq!(m.feature_report_id(), Some(1));
        assert_eq!(ReplyMatch::FirstByte(1).feature_report_id(), None);
        let request = Request {
            packet: Packet::HidOutput { report_id: 1, data: vec![0x77, 0x94] },
            reply: Some(m),
            timeout_ms: 100,
            retries: 1,
            settle_ms: 0,
        };
        assert_eq!(request.feature_report_id(), Some(1));
        assert_eq!(request.feature_data(1, &[0x01, 0x77, 0x94, 30]), &[0x77, 0x94, 30]);
        let input = Request { reply: Some(ReplyMatch::Bytes { report_id: 1, bytes: vec![(0, 0x01)] }), ..request };
        assert_eq!(input.feature_report_id(), None);
        assert_eq!(input.feature_data(1, &[0x01, 0x77]), &[0x01, 0x77]);
        assert_eq!(Request { reply: None, ..input }.feature_report_id(), None);
    }

    #[test]
    fn feature_data_drops_the_report_id_prefix_when_there_is_one() {
        let m = ReplyMatch::Feature { report_id: 1, bytes: vec![(0, 0x77), (1, 0x94)] };
        // As WebHID returns it (report id first), and without it.
        assert_eq!(m.feature_data(1, &[0x01, 0x77, 0x94, 30]), &[0x77, 0x94, 30]);
        assert_eq!(m.feature_data(1, &[0x77, 0x94, 30]), &[0x77, 0x94, 30]);
        // Data that is a reply only with its first byte keeps it.
        let starts_with_id = ReplyMatch::Feature { report_id: 1, bytes: vec![(0, 0x01), (1, 0x94)] };
        assert_eq!(starts_with_id.feature_data(1, &[0x01, 0x94, 30]), &[0x01, 0x94, 30]);
        // A reply either way, or neither: dropped, as WebHID puts the id first.
        assert_eq!(starts_with_id.feature_data(1, &[0x01, 0x01, 0x94]), &[0x01, 0x94]);
        assert_eq!(m.feature_data(1, &[0x01, 0x00, 0x00]), &[0x00, 0x00]);
        // Unnumbered reports have no prefix.
        assert_eq!(m.feature_data(0, &[0x00, 0x77]), &[0x00, 0x77]);
        assert_eq!(m.feature_data(1, &[]), &[] as &[u8]);
    }

    #[test]
    fn content_match_ignores_the_report_id() {
        let m = ReplyMatch::Content { bytes: vec![(0, 0xBB), (1, 0x0B), (4, 0x18)] };
        assert!(m.matches(0x07, &[0xBB, 0x0B, 0, 0, 0x18, 1, 10]));
        assert!(m.matches(0x4B, &[0xBB, 0x0B, 0, 0, 0x18, 1, 10]));
        assert!(!m.matches(0x07, &[0xBB, 0x0B, 0, 0, 0x16, 1, 10]));
        assert!(!m.matches(0x07, &[0xBB, 0x0B, 0]));
    }
}
