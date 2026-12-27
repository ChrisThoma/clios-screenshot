//! Structured failure for --json consumers. Modules keep returning plain
//! `Err(String)`; this boundary layer maps their messages (all defined in
//! this repo, so the substrings are stable) to a small taxonomy of stable
//! error codes that agents can branch on.

use crate::json::Obj;

pub struct Fail {
    pub code: &'static str,
    pub message: String,
    pub hint: Option<&'static str>,
    pub retryable: bool,
    /// Extra pre-serialized JSON fields (e.g. captures completed before a
    /// mid-burst failure), appended verbatim to the failure object.
    pub raw_fields: Vec<(&'static str, String)>,
}

impl Fail {
    pub fn usage(message: String) -> Fail {
        Fail {
            code: "usage",
            message,
            hint: Some("see --help"),
            retryable: false,
            raw_fields: Vec::new(),
        }
    }

    /// Attach a stable code to a module error message. `mode` is the capture
    /// mode that was running, when known — it decides the generic fallback.
    pub fn classify(mode: Option<&str>, message: String) -> Fail {
        let (code, hint, retryable) = taxonomy(mode, &message);
        Fail {
            code,
            message,
            hint,
            retryable,
            raw_fields: Vec::new(),
        }
    }

    pub fn to_json(&self) -> String {
        let mut obj = Obj::new();
        obj.bool("ok", false)
            .str("code", self.code)
            .str("message", &self.message)
            .opt_str("hint", self.hint)
            .bool("retryable", self.retryable);
        for (key, raw) in &self.raw_fields {
            obj.raw(key, raw);
        }
        obj.finish()
    }
}

fn taxonomy(mode: Option<&str>, message: &str) -> (&'static str, Option<&'static str>, bool) {
    if message.contains("Screen Recording permission") {
        return (
            "permission",
            Some("grant Screen Recording in System Settings > Privacy & Security, then rerun"),
            false,
        );
    }
    if message.contains("is not on screen")
        || message.contains("window never appeared")
        || message.contains("Could not launch iPhone Mirroring")
    {
        return (
            "no_window",
            Some("open -a \"iPhone Mirroring\" and finish pairing with the phone"),
            true,
        );
    }
    if message.contains("pymobiledevice3 not found") {
        return (
            "tool_missing",
            Some("brew install pipx && pipx install pymobiledevice3"),
            false,
        );
    }
    if message.contains("need a tunnel") {
        return (
            "tunnel_required",
            Some("run: pipx upgrade pymobiledevice3 (versions before 10 need sudo pymobiledevice3 remote tunneld running in another terminal)"),
            false,
        );
    }
    if message.contains("No iPhone detected over USB")
        || message.contains("hasn't trusted this Mac")
        || message.contains("Developer Mode is off")
        || message.contains("disk image isn't mounted")
    {
        return (
            "no_device",
            Some("connect the phone over USB, unlock it, and tap Trust"),
            false,
        );
    }
    if message.contains("shortcut") && message.contains("not found") {
        return (
            "shortcut_missing",
            Some("run: clios-screenshot setup remote"),
            false,
        );
    }
    if message.contains("No new clipboard image appeared within") {
        return (
            "timeout",
            Some("retry with a longer --wait, or check Handoff on both devices"),
            true,
        );
    }
    if message.contains("No image on the clipboard") {
        return (
            "no_clipboard_image",
            Some("on the phone: screenshot, tap the thumbnail, Copy — or pass --wait 30"),
            true,
        );
    }
    if message.contains("No clios-screenshot-*.png files") {
        return ("no_screenshots", Some("capture one first"), false);
    }
    if message.starts_with("Cannot write")
        || message.starts_with("Cannot move")
        || message.starts_with("Cannot create")
        || message.starts_with("Cannot read")
    {
        return ("io", None, false);
    }
    if mode.is_some() {
        return ("capture_failed", None, true);
    }
    ("unknown", None, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_of(mode: Option<&str>, message: &str) -> &'static str {
        Fail::classify(mode, message.to_string()).code
    }

    #[test]
    fn classifies_each_module_message() {
        assert_eq!(
            code_of(Some("mirror"), "screencapture reported success but produced no image. This usually means this terminal lacks Screen Recording permission."),
            "permission"
        );
        assert_eq!(
            code_of(Some("mirror"), "The iPhone Mirroring window exists but is not on screen (minimized or on another Space)."),
            "no_window"
        );
        assert_eq!(
            code_of(
                Some("mirror"),
                "Launched iPhone Mirroring but its window never appeared."
            ),
            "no_window"
        );
        assert_eq!(
            code_of(
                Some("device"),
                "pymobiledevice3 not found; --device needs it."
            ),
            "tool_missing"
        );
        assert_eq!(
            code_of(
                Some("device"),
                "Developer services on iOS 17+ need a tunnel."
            ),
            "tunnel_required"
        );
        assert_eq!(
            code_of(
                Some("device"),
                "No iPhone detected over USB. Plug the phone in with a cable."
            ),
            "no_device"
        );
        assert_eq!(
            code_of(Some("device"), "The phone hasn't trusted this Mac."),
            "no_device"
        );
        assert_eq!(
            code_of(
                Some("remote"),
                "Mac shortcut 'clios trigger' not found.\nA Focus named Clios..."
            ),
            "shortcut_missing"
        );
        assert_eq!(
            code_of(
                Some("remote"),
                "No new clipboard image appeared within 60s."
            ),
            "timeout"
        );
        assert_eq!(
            code_of(
                Some("clipboard"),
                "No image on the clipboard. On your iPhone: take a screenshot."
            ),
            "no_clipboard_image"
        );
        assert_eq!(
            code_of(None, "No clios-screenshot-*.png files in /tmp/x"),
            "no_screenshots"
        );
        assert_eq!(
            code_of(Some("mirror"), "Cannot move captured image to /x: denied"),
            "io"
        );
    }

    #[test]
    fn retryable_flags_match_taxonomy() {
        assert!(
            Fail::classify(
                Some("remote"),
                "No new clipboard image appeared within 60s.".into()
            )
            .retryable
        );
        assert!(
            !Fail::classify(
                Some("device"),
                "pymobiledevice3 not found; --device needs it.".into()
            )
            .retryable
        );
    }

    #[test]
    fn unmatched_messages_fall_back_by_mode() {
        assert_eq!(
            code_of(Some("device"), "something exploded"),
            "capture_failed"
        );
        assert!(Fail::classify(Some("device"), "something exploded".into()).retryable);
        assert_eq!(code_of(None, "something exploded"), "unknown");
    }

    #[test]
    fn usage_failures_are_coded() {
        let fail = Fail::usage("--wait only applies to --clipboard and --remote".into());
        assert_eq!(fail.code, "usage");
        assert!(!fail.retryable);
    }

    #[test]
    fn to_json_shape() {
        let json = Fail::usage("bad \"flag\"".into()).to_json();
        assert_eq!(
            json,
            r#"{"ok":false,"code":"usage","message":"bad \"flag\"","hint":"see --help","retryable":false}"#
        );
    }
}
