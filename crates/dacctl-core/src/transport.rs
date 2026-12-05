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

/// How to recognise the reply to a request among incoming input reports.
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
}

fn has_bytes(report: &[u8], bytes: &[(usize, u8)]) -> bool {
    bytes.iter().all(|&(offset, value)| report.get(offset) == Some(&value))
}

impl ReplyMatch {
    pub fn matches(&self, report_id: u8, report: &[u8]) -> bool {
        match self {
            ReplyMatch::FirstByte(b) => report_id == 0 && report.first() == Some(b),
            ReplyMatch::Bytes { report_id: id, bytes } => *id == report_id && has_bytes(report, bytes),
            ReplyMatch::Content { bytes } => has_bytes(report, bytes),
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
    fn content_match_ignores_the_report_id() {
        let m = ReplyMatch::Content { bytes: vec![(0, 0xBB), (1, 0x0B), (4, 0x18)] };
        assert!(m.matches(0x07, &[0xBB, 0x0B, 0, 0, 0x18, 1, 10]));
        assert!(m.matches(0x4B, &[0xBB, 0x0B, 0, 0, 0x18, 1, 10]));
        assert!(!m.matches(0x07, &[0xBB, 0x0B, 0, 0, 0x16, 1, 10]));
        assert!(!m.matches(0x07, &[0xBB, 0x0B, 0]));
    }
}
