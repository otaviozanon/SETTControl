//! Super I/O chip names by ID, from LibreHardwareMonitor's `LpcIO.cs` detection table.

/// Nuvoton chips: `id` = config register 0x20, `rev` = 0x21.
pub fn nuvoton_name(id: u8, rev: u8) -> Option<&'static str> {
    Some(match (id, rev) {
        (0xB4, r) if r & 0xF0 == 0x70 => "NCT6771F",
        (0xC3, r) if r & 0xF0 == 0x30 => "NCT6776F",
        (0xC4, r) if r & 0xF0 == 0x50 => "NCT610XD",
        (0xC5, r) if r & 0xF0 == 0x60 => "NCT6779D",
        (0xC7, 0x32) => "NCT6683D",
        (0xC8, 0x03) => "NCT6791D",
        (0xC9, 0x11) => "NCT6792D",
        (0xC9, 0x13) => "NCT6792DA",
        (0xD1, 0x21) => "NCT6793D",
        (0xD3, 0x52) => "NCT6795D",
        (0xD4, 0x23) => "NCT6796D",
        (0xD4, 0x2A) => "NCT6796DR",
        (0xD4, 0x51) => "NCT6797D",
        (0xD4, 0x2B) => "NCT6798D",
        (0xD4, 0x40 | 0x41) => "NCT6686D",
        (0xD5, 0x92) => "NCT6687D",
        (0xD8, 0x02) => "NCT6799D",
        (0xD8, 0x06) => "NCT6701D",
        _ => return None,
    })
}

/// ITE chips: word read from config registers 0x20-0x21.
pub fn ite_name(id: u16) -> Option<&'static str> {
    Some(match id {
        0x8613 => "IT8613E",
        0x8620 => "IT8620E",
        0x8625 => "IT8625E",
        0x8628 => "IT8628E",
        0x8631 => "IT8631E",
        0x8638 => "IT8638E",
        0x8655 => "IT8655E",
        0x8665 => "IT8665E",
        0x8686 => "IT8686E",
        0x8688 => "IT8688E",
        0x8689 => "IT8689E",
        0x8695 => "IT87952E",
        0x8696 => "IT8696E",
        0x8705 => "IT8705F",
        0x8712 => "IT8712F",
        0x8716 => "IT8716F",
        0x8718 => "IT8718F",
        0x8720 => "IT8720F",
        0x8721 => "IT8721F",
        0x8726 => "IT8726F",
        0x8728 => "IT8728F",
        0x8733 => "IT8792E",
        0x8771 => "IT8771E",
        0x8772 => "IT8772E",
        0x8790 => "IT8790E",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nuvoton_exact_revision() {
        assert_eq!(nuvoton_name(0xD4, 0x2B), Some("NCT6798D"));
        assert_eq!(nuvoton_name(0xD8, 0x02), Some("NCT6799D"));
    }

    #[test]
    fn nuvoton_masked_revision() {
        assert_eq!(nuvoton_name(0xC3, 0x33), Some("NCT6776F"));
        assert_eq!(nuvoton_name(0xC3, 0x43), None);
    }

    #[test]
    fn ite_by_word_id() {
        assert_eq!(ite_name(0x8688), Some("IT8688E"));
        assert_eq!(ite_name(0x8733), Some("IT8792E"));
        assert_eq!(ite_name(0x1234), None);
    }
}
