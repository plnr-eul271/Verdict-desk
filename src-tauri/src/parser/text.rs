use crate::error::AppError;

pub fn decode_text_bytes(bytes: &[u8]) -> (String, String) {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = String::from_utf8_lossy(&bytes[3..]).into_owned();
        return (text, "UTF-8".to_string());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let mut units = Vec::with_capacity((bytes.len().saturating_sub(2)) / 2);
        let mut chunks = bytes[2..].chunks_exact(2);
        for chunk in &mut chunks {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let text = String::from_utf16_lossy(&units);
        return (text, "UTF-16LE".to_string());
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let mut units = Vec::with_capacity((bytes.len().saturating_sub(2)) / 2);
        let mut chunks = bytes[2..].chunks_exact(2);
        for chunk in &mut chunks {
            units.push(u16::from_be_bytes([chunk[0], chunk[1]]));
        }
        let text = String::from_utf16_lossy(&units);
        return (text, "UTF-16BE".to_string());
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.to_string(), "UTF-8".to_string());
    }
    let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(bytes);
    (decoded.into_owned(), "windows-1251".to_string())
}

pub fn normalize_markdown(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    let mut blank_run = 0usize;
    for line in normalized.split('\n') {
        let trimmed_end = line.trim_end();
        if trimmed_end.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 1 {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            lines.push(trimmed_end.to_string());
        }
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    lines.join("\n")
}

pub fn extract_plain_text(bytes: &[u8]) -> Result<(String, String), AppError> {
    let (text, encoding) = decode_text_bytes(bytes);
    Ok((normalize_markdown(&text), encoding))
}

#[derive(Clone)]
struct RtfState {
    skip: bool,
    uc_skip: usize,
}

fn is_ignorable_destination(destination: &str) -> bool {
    matches!(
        destination,
        "fonttbl"
            | "colortbl"
            | "stylesheet"
            | "info"
            | "pict"
            | "object"
            | "header"
            | "footer"
            | "headerl"
            | "headerr"
            | "footerl"
            | "footerr"
            | "listtable"
            | "listoverridetable"
            | "rsidtbl"
            | "generator"
            | "xmlnstbl"
            | "themedata"
            | "colorschememapping"
            | "latentstyles"
            | "datastore"
            | "fldinst"
            | "footnote"
            | "annotation"
            | "atnid"
            | "atnauthor"
    )
}

pub fn extract_rtf(bytes: &[u8]) -> Result<String, AppError> {
    let mut output = String::new();
    let mut stack: Vec<RtfState> = vec![RtfState {
        skip: false,
        uc_skip: 1,
    }];
    let mut index = 0usize;
    let mut pending_skip_chars = 0usize;
    let mut group_start = true;

    let current_skip = |stack: &[RtfState]| stack.last().map(|state| state.skip).unwrap_or(false);
    let current_uc = |stack: &[RtfState]| stack.last().map(|state| state.uc_skip).unwrap_or(1);

    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            b'{' => {
                let parent = stack
                    .last()
                    .cloned()
                    .unwrap_or(RtfState { skip: false, uc_skip: 1 });
                stack.push(parent);
                index += 1;
                group_start = true;
            }
            b'}' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                index += 1;
                group_start = true;
            }
            b'\\' => {
                index += 1;
                if index >= bytes.len() {
                    break;
                }
                let next = bytes[index];
                if next == b'*' {
                    if let Some(state) = stack.last_mut() {
                        state.skip = true;
                    }
                    index += 1;
                    group_start = false;
                    continue;
                }
                if next.is_ascii_alphabetic() {
                    let word_start = index;
                    while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                        index += 1;
                    }
                    let word = String::from_utf8_lossy(&bytes[word_start..index]).into_owned();
                    let mut parameter: Option<i32> = None;
                    let mut negative = false;
                    if index < bytes.len() && bytes[index] == b'-' {
                        negative = true;
                        index += 1;
                    }
                    let digit_start = index;
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        index += 1;
                    }
                    if index > digit_start {
                        if let Ok(value) = String::from_utf8_lossy(&bytes[digit_start..index]).parse::<i32>() {
                            parameter = Some(if negative { -value } else { value });
                        }
                    }
                    if index < bytes.len() && bytes[index] == b' ' {
                        index += 1;
                    }

                    if group_start {
                        group_start = false;
                        if is_ignorable_destination(&word) {
                            if let Some(state) = stack.last_mut() {
                                state.skip = true;
                            }
                        }
                    }

                    if current_skip(&stack) {
                        if word == "uc" {
                            if let Some(state) = stack.last_mut() {
                                state.uc_skip = parameter.unwrap_or(1).max(0) as usize;
                            }
                        }
                        continue;
                    }

                    match word.as_str() {
                        "uc" => {
                            if let Some(state) = stack.last_mut() {
                                state.uc_skip = parameter.unwrap_or(1).max(0) as usize;
                            }
                        }
                        "u" => {
                            if let Some(value) = parameter {
                                let code = if value < 0 {
                                    (value + 65536) as u32
                                } else {
                                    value as u32
                                };
                                if let Some(character) = char::from_u32(code) {
                                    output.push(character);
                                }
                                pending_skip_chars = current_uc(&stack);
                            }
                        }
                        "par" => output.push_str("\n\n"),
                        "line" => output.push('\n'),
                        "tab" => output.push('\t'),
                        "emdash" => output.push('—'),
                        "endash" => output.push('–'),
                        "lquote" => output.push('‘'),
                        "rquote" => output.push('’'),
                        "ldblquote" => output.push('«'),
                        "rdblquote" => output.push('»'),
                        "bullet" => output.push('•'),
                        "page" => output.push_str("\n\n<!-- page break -->\n\n"),
                        _ => {}
                    }
                } else if next == b'\'' {
                    index += 1;
                    if index + 1 < bytes.len() {
                        let hex_pair = &bytes[index..index + 2];
                        if let Ok(hex_text) = std::str::from_utf8(hex_pair) {
                            if let Ok(value) = u8::from_str_radix(hex_text, 16) {
                                if !current_skip(&stack) {
                                    if pending_skip_chars > 0 {
                                        pending_skip_chars -= 1;
                                    } else {
                                        let byte = [value];
                                        let (decoded, _, _) =
                                            encoding_rs::WINDOWS_1251.decode(&byte);
                                        output.push_str(&decoded);
                                    }
                                }
                            }
                        }
                        index += 2;
                    }
                    group_start = false;
                } else {
                    index += 1;
                    if !current_skip(&stack) {
                        match next {
                            b'~' => output.push('\u{00A0}'),
                            b'-' => {}
                            b'_' => output.push('-'),
                            b'\\' => output.push('\\'),
                            b'{' => output.push('{'),
                            b'}' => output.push('}'),
                            b'\n' | b'\r' => output.push('\n'),
                            _ => {}
                        }
                    }
                    group_start = false;
                }
            }
            b'\r' | b'\n' => {
                index += 1;
                group_start = false;
            }
            _ => {
                if !current_skip(&stack) {
                    if pending_skip_chars > 0 {
                        pending_skip_chars -= 1;
                    } else {
                        let raw_byte = [byte];
                        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(&raw_byte);
                        output.push_str(&decoded);
                    }
                }
                index += 1;
                group_start = false;
            }
        }
    }

    Ok(normalize_markdown(&output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_windows_1251_when_utf8_is_invalid() -> Result<(), AppError> {
        let cp1251 = vec![0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2];
        let (text, encoding) = decode_text_bytes(&cp1251);
        assert_eq!(text, "Привет");
        assert_eq!(encoding, "windows-1251");
        Ok(())
    }

    #[test]
    fn extracts_rtf_paragraphs_and_unicode() -> Result<(), AppError> {
        let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Times;}}\pard \'CF\'F0\'E8\'E2\'E5\'F2\par \u1040?\u1082?\u1090?}";
        let text = extract_rtf(rtf)?;
        assert!(text.contains("Привет"));
        assert!(text.contains("Акт"));
        Ok(())
    }
}
