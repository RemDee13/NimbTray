//! Byte layouts of Windows clipboard formats. Plain data, so it is tested on every system.

/// `CF_UNICODETEXT`: UTF-16 with a closing zero.
pub fn encode_text(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Reads up to the first zero. The memory block is often longer than the text.
pub fn decode_text(bytes: &[u8]) -> String {
    let units = bytes.as_chunks().0.iter().copied().map(u16::from_le_bytes);
    let units: Vec<u16> = units.take_while(|unit| *unit != 0).collect();
    String::from_utf16_lossy(&units)
}

/// `CF_HDROP`: a `DROPFILES` header, then paths with a closing zero each, then one more zero.
pub fn encode_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<u8> {
    const HEADER_BYTES: u32 = 20;
    let mut out = Vec::new();
    out.extend(HEADER_BYTES.to_le_bytes());
    // Drop point and the flag that belongs to it, unused on the clipboard.
    out.extend([0; 12]);
    // The paths are UTF-16.
    out.extend(1u32.to_le_bytes());
    for path in paths {
        out.extend(encode_text(path));
    }
    out.extend([0, 0]);
    out
}

/// `notepad.exe` from a full path.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trip() {
        let text = "Привет 👋\r\nmir";
        assert_eq!(decode_text(&encode_text(text)), text);
        assert_eq!(decode_text(&[encode_text("a"), b"rubbish".to_vec()].concat()), "a");
        assert_eq!(decode_text(b"a"), "");
        assert_eq!(decode_text(&[b'a', 0]), "a");
    }

    #[test]
    fn path_list_layout() {
        let bytes = encode_paths([r"C:\a", r"D:\b"]);
        assert_eq!(bytes[..4], [20, 0, 0, 0]);
        assert_eq!(bytes[16..20], [1, 0, 0, 0]);
        let units: Vec<u16> =
            bytes[20..].as_chunks().0.iter().copied().map(u16::from_le_bytes).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "C:\\a\0D:\\b\0\0");
    }

    #[test]
    fn file_name_of_a_process() {
        assert_eq!(file_name(r"C:\Program Files\App\app.exe"), "app.exe");
        assert_eq!(file_name("app.exe"), "app.exe");
    }
}
