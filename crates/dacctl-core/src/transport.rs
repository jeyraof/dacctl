/// USB HID vendor and product id pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HidId {
    pub vendor_id: u16,
    pub product_id: u16,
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
}

impl Packet {
    /// Report payload, without any report id prefix.
    pub fn data(&self) -> &[u8] {
        match self {
            Packet::HidOutput { data, .. } => data,
        }
    }

    /// Buffer for native HID APIs, which expect the report id (0 for unnumbered) as the first byte.
    pub fn hid_native_bytes(&self) -> Vec<u8> {
        match self {
            Packet::HidOutput { report_id, data } => {
                let mut out = Vec::with_capacity(data.len() + 1);
                out.push(*report_id);
                out.extend_from_slice(data);
                out
            }
        }
    }
}

/// How to recognise the reply to a request among incoming input reports.
///
/// Input reports are passed without a report id prefix, the way WebHID and hidapi deliver them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyMatch {
    FirstByte(u8),
}

impl ReplyMatch {
    pub fn matches(&self, report: &[u8]) -> bool {
        match self {
            ReplyMatch::FirstByte(b) => report.first() == Some(b),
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
}

impl Request {
    pub fn is_reply(&self, report: &[u8]) -> bool {
        self.reply.is_some_and(|m| m.matches(report))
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
    }

    #[test]
    fn fire_and_forget_requests_accept_no_reply() {
        let r = Request {
            packet: Packet::HidOutput { report_id: 0, data: vec![1] },
            reply: None,
            timeout_ms: 0,
            retries: 0,
        };
        assert!(!r.is_reply(&[1]));
    }
}
