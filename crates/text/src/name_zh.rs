//! Chinese family names straight out of a font's own `name` table.
//!
//! `craft-font-catalog` reads the SFNT name records FilmCraft needs for the picker (family, style,
//! weight); the Chinese family name is ours: typographic family (nameID 16) first — the legacy
//! name (1) often carries a style suffix like `思源黑体 CN Bold` — and only from records tagged
//! with a Chinese language id, because some families hang their own script on `zh-CN` (an Indic
//! family did) and a label with no CJK character would draw as tofu.

fn be16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(o)?, *b.get(o + 1)?]))
}

/// Whether `c` is a character a Chinese font label is expected to use.
fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff)
}

/// The family's Chinese name from its `name` table, if it has one.
pub fn family_zh(bytes: &[u8]) -> Option<String> {
    let typographic = name_string_zh(bytes, 16);
    typographic.or_else(|| name_string_zh(bytes, 1))
}

/// One `name` record, preferring Simplified Chinese (0x804) over the other Chinese locales.
fn name_string_zh(b: &[u8], id: u16) -> Option<String> {
    const ZH: [u16; 4] = [0x804, 0x1004, 0x404, 0xc04];
    let count = be16(b, 2)? as usize;
    let storage = be16(b, 4)? as usize;
    let mut best: Option<(usize, String)> = None;
    for i in 0..count {
        let r = 6 + i * 12;
        let (plat, enc, lang, nid, len, off) =
            (be16(b, r)?, be16(b, r + 2)?, be16(b, r + 4)?, be16(b, r + 6)?, be16(b, r + 8)? as usize, be16(b, r + 10)? as usize);
        if nid != id || plat != 3 || !(enc == 1 || enc == 10) {
            continue;
        }
        let Some(rank) = ZH.iter().position(|l| *l == lang) else { continue };
        if best.as_ref().is_some_and(|(current, _)| *current <= rank) {
            continue;
        }
        let Some(raw) = b.get(storage + off..storage + off + len) else { continue };
        let u: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        best = Some((rank, String::from_utf16_lossy(&u)));
    }
    best.map(|(_, s)| s).filter(|s| !s.trim().is_empty() && s.chars().any(is_cjk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latin_family_has_no_chinese_name() {
        assert_eq!(family_zh(crate::fonts::INTER_BOLD), None);
    }

    #[test]
    fn only_labels_with_chinese_characters_count() {
        let dirs = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts"];
        for d in dirs {
            let Ok(entries) = std::fs::read_dir(d) else { continue };
            for e in entries.flatten().take(400) {
                let Ok(bytes) = std::fs::read(e.path()) else { continue };
                if let Some(name) = family_zh(&bytes) {
                    assert!(name.chars().any(is_cjk), "{name} has no CJK character");
                    return;
                }
            }
        }
    }
}
