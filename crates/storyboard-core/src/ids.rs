/// Returns whether `s` is a non-reserved storyboard identifier.
pub fn is_valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
        && !matches!(s, "__proto__" | "constructor" | "prototype")
}

/// Returns whether `s` is a relative, project-contained media path.
pub fn is_safe_media_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 1000
        && !s.starts_with('/')
        && !s
            .chars()
            .any(|character| character == ':' || character == '\\' || character.is_control())
        && !s.split(['/', '?', '#']).any(|segment| segment == "..")
}
