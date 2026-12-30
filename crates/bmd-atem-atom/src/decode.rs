//! Typed, zero-allocation decoders for switcher-to-controller atoms.
//!
//! [`decode_atom`] turns the raw payload of a received atom into a
//! [`SwitcherAtom`] that borrows directly from the receive buffer. Nothing is
//! copied and nothing is allocated; unknown atoms and payloads that are too
//! short for the fields they carry return `None`, so callers can ignore them
//! without indexing raw offsets.

use crate::{FourCc, RawAtomSlice};

/// A switcher state atom decoded from a receive buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherAtom<'a> {
    /// `PrgI`: program input for `me`.
    ///
    /// Source `0` is BLACK, a real input, and is reported as `Some(0)`.
    ProgramInput { me: u8, source: u16 },
    /// `PrvI`: preview input for `me`.
    ///
    /// Source `0` is BLACK, a real input, and is reported as `Some(0)`.
    PreviewInput { me: u8, source: u16 },
    /// `TrPs`: transition position and progress for `me`.
    ///
    /// `in_transition` reflects bit 0 of the flags byte, matching the existing
    /// firmware behaviour; the other flag bits are reserved.
    TransitionPosition { me: u8, in_transition: bool, frames_remaining: u8, position: u16 },
    /// `InPr`: input properties.
    ///
    /// `long_name` and `short_name` are the raw fixed-width fields from the
    /// payload (20 and 4 bytes). Use [`trim_ascii_name`] to obtain the
    /// NUL/whitespace-trimmed display name.
    InputProperties { source: u16, long_name: &'a [u8], short_name: &'a [u8] },
    /// `_top`: topology. `me_count` is the number of mix effects.
    Topology { me_count: u8 },
    /// `TrSS`: transition style for `me`.
    TransitionStatus { me: u8, style: u8 },
    /// `TMxP`: mix transition rate for `me`.
    MixRate { me: u8, rate: u8 },
    /// `TDpP`: dip transition rate for `me`.
    DipRate { me: u8, rate: u8 },
    /// `TWpP`: wipe transition rate for `me`.
    WipeRate { me: u8, rate: u8 },
    /// `TDvP`: DVE transition rate for `me`.
    DveRate { me: u8, rate: u8 },
    /// `InCm`: the switcher has finished its initial state dump.
    InitComplete,
}

impl<'a> RawAtomSlice<'a> {
    /// Decodes this atom as a [`SwitcherAtom`] if it is one we understand.
    ///
    /// Equivalent to `decode_atom(self.name, self.data)`; the result borrows
    /// from the original payload, not from the temporary slice value.
    #[must_use]
    pub fn decode(&self) -> Option<SwitcherAtom<'a>> {
        decode_atom(self.name, self.data)
    }
}

/// Decodes a switcher state atom from its FourCC and payload bytes.
///
/// Returns `None` for unknown atoms and for payloads shorter than the fields
/// they claim to carry. Bytes after the decoded fields are ignored.
#[must_use]
pub fn decode_atom(name: FourCc, data: &[u8]) -> Option<SwitcherAtom<'_>> {
    match &name.0 {
        // ATEM Mini capture: [00 00 00 04] (program = source 4).
        b"PrgI" if data.len() >= 4 => {
            Some(SwitcherAtom::ProgramInput { me: data[0], source: be_u16(data, 2) })
        }
        // ATEM Mini capture: [00 00 00 01 00 00 00 00] (preview = source 1).
        b"PrvI" if data.len() >= 4 => {
            Some(SwitcherAtom::PreviewInput { me: data[0], source: be_u16(data, 2) })
        }
        // me, flags, frames remaining, pad, position (u16), pad.
        b"TrPs" if data.len() >= 6 => Some(SwitcherAtom::TransitionPosition {
            me: data[0],
            in_transition: data[1] & 1 != 0,
            frames_remaining: data[2],
            position: be_u16(data, 4),
        }),
        // source (u16), long name (20), short name (4), then more properties.
        b"InPr" if data.len() >= 26 => Some(SwitcherAtom::InputProperties {
            source: be_u16(data, 0),
            long_name: &data[2..22],
            short_name: &data[22..26],
        }),
        b"_top" if !data.is_empty() => Some(SwitcherAtom::Topology { me_count: data[0] }),
        b"TrSS" if data.len() >= 2 => {
            Some(SwitcherAtom::TransitionStatus { me: data[0], style: data[1] })
        }
        b"TMxP" if data.len() >= 2 => Some(SwitcherAtom::MixRate { me: data[0], rate: data[1] }),
        b"TDpP" if data.len() >= 2 => Some(SwitcherAtom::DipRate { me: data[0], rate: data[1] }),
        b"TWpP" if data.len() >= 2 => Some(SwitcherAtom::WipeRate { me: data[0], rate: data[1] }),
        b"TDvP" if data.len() >= 2 => Some(SwitcherAtom::DveRate { me: data[0], rate: data[1] }),
        b"InCm" => Some(SwitcherAtom::InitComplete),
        _ => None,
    }
}

/// Returns the printable-ASCII display name from a fixed-width `InPr` field.
///
/// The name ends at the first NUL, non-printable byte or non-ASCII byte, then
/// trailing spaces and tabs are removed. A slice into `bytes` is returned, so
/// this never allocates. An empty result means the field carries no usable
/// name; callers should fall back to the short name or the raw source number.
#[must_use]
pub fn trim_ascii_name(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| !(0x20..=0x7e).contains(&b)).unwrap_or(bytes.len());
    let mut name = &bytes[..end];
    while let Some((&last, rest)) = name.split_last() {
        if last == b' ' || last == b'\t' {
            name = rest;
        } else {
            break;
        }
    }
    name
}

#[inline]
fn be_u16(data: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([data[offset], data[offset + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AtomIter, FourCc};

    /// `InPr` payload captured from an ATEM Mini (`captures/live1.hex`).
    const INPR_BLACK: &[u8] = &[
        0x00, 0x00, b'B', b'l', b'a', b'c', b'k', 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, b'B', b'L', b'K', 0x00, 0x00, 0x01, 0x00, 0x01,
        0x00, 0x01, 0x00, 0x01, 0x00, 0x10, 0x01,
    ];

    #[test]
    fn atem_mini_program_and_preview_vectors() {
        assert_eq!(
            decode_atom(FourCc(*b"PrgI"), &[0, 0, 0, 4]),
            Some(SwitcherAtom::ProgramInput { me: 0, source: 4 })
        );
        assert_eq!(
            decode_atom(FourCc(*b"PrvI"), &[0, 0, 0, 1, 0, 0, 0, 0]),
            Some(SwitcherAtom::PreviewInput { me: 0, source: 1 })
        );
        // M/E 2, source 0x0102.
        assert_eq!(
            decode_atom(FourCc(*b"PrgI"), &[2, 0, 0x01, 0x02]),
            Some(SwitcherAtom::ProgramInput { me: 2, source: 0x0102 })
        );
    }

    #[test]
    fn source_zero_is_black_not_unknown() {
        assert_eq!(
            decode_atom(FourCc(*b"PrgI"), &[0, 0, 0, 0]),
            Some(SwitcherAtom::ProgramInput { me: 0, source: 0 })
        );
        assert_eq!(
            decode_atom(FourCc(*b"PrvI"), &[0, 0, 0, 0]),
            Some(SwitcherAtom::PreviewInput { me: 0, source: 0 })
        );
    }

    #[test]
    fn atem_mini_inpr_vector() {
        let atom = decode_atom(FourCc(*b"InPr"), INPR_BLACK).unwrap();
        let SwitcherAtom::InputProperties { source, long_name, short_name } = atom else {
            panic!("expected InputProperties, got {atom:?}");
        };
        assert_eq!(source, 0);
        assert_eq!(long_name.len(), 20);
        assert_eq!(short_name.len(), 4);
        assert_eq!(trim_ascii_name(long_name), b"Black");
        assert_eq!(trim_ascii_name(short_name), b"BLK");
        // Raw fields are untouched by the decoder.
        assert_eq!(long_name[5], 0);
        assert_eq!(short_name[3], 0);
    }

    #[test]
    fn atem_mini_transition_vectors() {
        // TrPs captured from an ATEM Mini: idle, 15 frames remaining.
        assert_eq!(
            decode_atom(FourCc(*b"TrPs"), &[0, 0, 0x0f, 0, 0, 0, 0, 0]),
            Some(SwitcherAtom::TransitionPosition {
                me: 0,
                in_transition: false,
                frames_remaining: 15,
                position: 0,
            })
        );
        // Running transition: me 0, flags bit 0 set, 25 frames, position 0x0102.
        assert_eq!(
            decode_atom(FourCc(*b"TrPs"), &[0, 1, 0x19, 0, 0x01, 0x02, 0, 0]),
            Some(SwitcherAtom::TransitionPosition {
                me: 0,
                in_transition: true,
                frames_remaining: 0x19,
                position: 0x0102,
            })
        );
        // Only bit 0 of the flags byte is the running flag.
        assert_eq!(
            decode_atom(FourCc(*b"TrPs"), &[1, 0xfe, 0, 0, 0, 0]),
            Some(SwitcherAtom::TransitionPosition {
                me: 1,
                in_transition: false,
                frames_remaining: 0,
                position: 0,
            })
        );
        assert_eq!(
            decode_atom(FourCc(*b"TrPs"), &[1, 0xff, 0, 0, 0, 0]),
            Some(SwitcherAtom::TransitionPosition {
                me: 1,
                in_transition: true,
                frames_remaining: 0,
                position: 0,
            })
        );
    }

    #[test]
    fn atem_mini_style_rate_and_topology_vectors() {
        assert_eq!(
            decode_atom(FourCc(*b"TrSS"), &[0, 0, 1, 0, 1, 0, 0, 0]),
            Some(SwitcherAtom::TransitionStatus { me: 0, style: 0 })
        );
        assert_eq!(
            decode_atom(FourCc(*b"TMxP"), &[0, 0x0f, 0, 0]),
            Some(SwitcherAtom::MixRate { me: 0, rate: 15 })
        );
        assert_eq!(
            decode_atom(FourCc(*b"TDpP"), &[0, 0x1e, 0x07, 0xd1]),
            Some(SwitcherAtom::DipRate { me: 0, rate: 30 })
        );
        assert_eq!(
            decode_atom(FourCc(*b"TWpP"), &[0, 0x1e, 0x06, 0, 0, 0, 0x07, 0xd1]),
            Some(SwitcherAtom::WipeRate { me: 0, rate: 30 })
        );
        assert_eq!(
            decode_atom(FourCc(*b"TDvP"), &[0, 0x1e, 0x1e, 0x1c, 0x0b, 0xc2]),
            Some(SwitcherAtom::DveRate { me: 0, rate: 30 })
        );
        // _top captured from an ATEM Mini: payload starts 01 0e 01 01 ...
        assert_eq!(
            decode_atom(FourCc(*b"_top"), &[0x01, 0x0e, 0x01, 0x01, 0, 1]),
            Some(SwitcherAtom::Topology { me_count: 1 })
        );
        assert_eq!(decode_atom(FourCc(*b"InCm"), &[]), Some(SwitcherAtom::InitComplete));
    }

    #[test]
    fn short_payloads_are_rejected() {
        let name = |b: &[u8; 4]| FourCc(*b);
        assert_eq!(decode_atom(name(b"PrgI"), &[0, 0, 1]), None);
        assert_eq!(decode_atom(name(b"PrvI"), &[]), None);
        assert_eq!(decode_atom(name(b"TrPs"), &[0, 1, 0, 0, 0]), None);
        assert_eq!(decode_atom(name(b"InPr"), &INPR_BLACK[..25]), None);
        assert_eq!(decode_atom(name(b"_top"), &[]), None);
        assert_eq!(decode_atom(name(b"TrSS"), &[0]), None);
        assert_eq!(decode_atom(name(b"TMxP"), &[0]), None);
        assert_eq!(decode_atom(name(b"TDpP"), &[]), None);
        assert_eq!(decode_atom(name(b"TWpP"), &[0]), None);
        assert_eq!(decode_atom(name(b"TDvP"), &[]), None);
    }

    #[test]
    fn unknown_atoms_and_commands_are_not_decoded() {
        assert_eq!(decode_atom(FourCc(*b"DCut"), &[0, 0, 0, 0]), None);
        assert_eq!(decode_atom(FourCc(*b"CPgI"), &[0, 0, 0, 1]), None);
        assert_eq!(decode_atom(FourCc([0, 0, 0, 0]), &[]), None);
    }

    #[test]
    fn raw_atom_slice_decode_borrows_the_payload() {
        let slice = RawAtomSlice { name: FourCc(*b"PrvI"), data: &[2, 0, 0x12, 0x34, 9, 9] };
        assert_eq!(slice.decode(), Some(SwitcherAtom::PreviewInput { me: 2, source: 0x1234 }));
    }

    #[test]
    fn decode_works_through_atom_iter() {
        let blob = [
            0x00, 0x0c, 0x00, 0x00, b'P', b'r', b'g', b'I', 0, 0, 0, 5, //
            0x00, 0x0c, 0x00, 0x00, b'P', b'r', b'v', b'I', 0, 0, 0, 6,
        ];
        let decoded: alloc::vec::Vec<_> =
            AtomIter::new(&blob).map(|a| a.unwrap().decode().unwrap()).collect();
        assert_eq!(
            decoded,
            alloc::vec![
                SwitcherAtom::ProgramInput { me: 0, source: 5 },
                SwitcherAtom::PreviewInput { me: 0, source: 6 },
            ]
        );
    }

    #[test]
    fn trim_ascii_name_stops_at_nul_or_non_printable() {
        assert_eq!(trim_ascii_name(b"STILL1 "), b"STILL1");
        assert_eq!(trim_ascii_name(b"STILL1\t "), b"STILL1");
        assert_eq!(trim_ascii_name(b"STILL1\0junk"), b"STILL1");
        assert_eq!(trim_ascii_name(b"CAM\x80ERA"), b"CAM");
        assert_eq!(trim_ascii_name(b"CAM\x01ERA"), b"CAM");
        assert_eq!(trim_ascii_name(b" CAM "), b" CAM");
        assert_eq!(trim_ascii_name(b"   "), b"");
        assert_eq!(trim_ascii_name(b""), b"");
        assert_eq!(trim_ascii_name(b"\0ABC"), b"");
    }
}
