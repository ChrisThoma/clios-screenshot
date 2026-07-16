//! Minimal hand-rolled JSON emission for --json output. No parsing here;
//! keeping serialization local avoids a serde dependency for a handful of
//! small, flat objects.

/// Escape a string for use inside a JSON string literal (no surrounding quotes).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Push-based JSON object builder.
pub struct Obj {
    buf: String,
    first: bool,
}

impl Obj {
    pub fn new() -> Obj {
        Obj {
            buf: String::from("{"),
            first: true,
        }
    }

    fn key(&mut self, key: &str) {
        if !self.first {
            self.buf.push(',');
        }
        self.first = false;
        self.buf.push('"');
        self.buf.push_str(&escape(key));
        self.buf.push_str("\":");
    }

    pub fn str(&mut self, key: &str, val: &str) -> &mut Self {
        self.key(key);
        self.buf.push('"');
        self.buf.push_str(&escape(val));
        self.buf.push('"');
        self
    }

    /// Emit the field only when the value is present.
    pub fn opt_str(&mut self, key: &str, val: Option<&str>) -> &mut Self {
        if let Some(val) = val {
            self.str(key, val);
        }
        self
    }

    pub fn u64(&mut self, key: &str, val: u64) -> &mut Self {
        self.key(key);
        self.buf.push_str(&val.to_string());
        self
    }

    pub fn opt_u64(&mut self, key: &str, val: Option<u64>) -> &mut Self {
        if let Some(val) = val {
            self.u64(key, val);
        }
        self
    }

    pub fn bool(&mut self, key: &str, val: bool) -> &mut Self {
        self.key(key);
        self.buf.push_str(if val { "true" } else { "false" });
        self
    }

    /// Insert a pre-built JSON value (array or object) verbatim.
    #[allow(dead_code)] // wired up with --count / --auto
    pub fn raw(&mut self, key: &str, raw_json: &str) -> &mut Self {
        self.key(key);
        self.buf.push_str(raw_json);
        self
    }

    pub fn finish(&mut self) -> String {
        let mut buf = std::mem::take(&mut self.buf);
        buf.push('}');
        buf
    }
}

/// Build a JSON array from pre-serialized element strings.
#[allow(dead_code)] // wired up with --count / --auto
pub fn array<I: IntoIterator<Item = String>>(items: I) -> String {
    let mut buf = String::from("[");
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            buf.push(',');
        }
        buf.push_str(&item);
    }
    buf.push(']');
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_handles_quotes_backslashes_and_whitespace() {
        assert_eq!(escape(r#"a"b"#), r#"a\"b"#);
        assert_eq!(escape(r"a\b"), r"a\\b");
        assert_eq!(escape("a\nb\rc\td"), r"a\nb\rc\td");
    }

    #[test]
    fn escape_encodes_control_chars_as_unicode() {
        assert_eq!(escape("\u{1}"), "\\u0001");
        assert_eq!(escape("\u{1f}"), "\\u001f");
    }

    #[test]
    fn escape_passes_utf8_through() {
        assert_eq!(escape("héllo 📱"), "héllo 📱");
    }

    #[test]
    fn object_with_mixed_field_types() {
        let json = Obj::new()
            .str("path", "/tmp/a.png")
            .u64("bytes", 42)
            .bool("ok", true)
            .finish();
        assert_eq!(json, r#"{"path":"/tmp/a.png","bytes":42,"ok":true}"#);
    }

    #[test]
    fn opt_str_omits_absent_keys() {
        let json = Obj::new()
            .opt_str("hint", None)
            .opt_str("label", Some("x"))
            .opt_u64("width", None)
            .finish();
        assert_eq!(json, r#"{"label":"x"}"#);
    }

    #[test]
    fn empty_object_and_array() {
        assert_eq!(Obj::new().finish(), "{}");
        assert_eq!(array(Vec::<String>::new()), "[]");
    }

    #[test]
    fn raw_nests_arrays_of_objects() {
        let inner = array(vec![
            Obj::new().str("mode", "mirror").finish(),
            Obj::new().str("mode", "device").finish(),
        ]);
        let json = Obj::new().bool("ok", true).raw("attempts", &inner).finish();
        assert_eq!(
            json,
            r#"{"ok":true,"attempts":[{"mode":"mirror"},{"mode":"device"}]}"#
        );
    }

    #[test]
    fn keys_and_values_are_escaped() {
        let json = Obj::new().str("a\"b", "c\\d").finish();
        assert_eq!(json, r#"{"a\"b":"c\\d"}"#);
    }
}
