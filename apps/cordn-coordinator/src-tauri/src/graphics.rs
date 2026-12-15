use std::{env, ffi::OsStr, path::Path};

const DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

fn needs_workaround(nvidia: bool, setting: Option<&OsStr>) -> bool {
    nvidia && setting.is_none()
}

// Run before Tauri starts threads or initializes WebKitGTK.
pub(super) fn configure() {
    let nvidia = Path::new("/proc/driver/nvidia/version").exists()
        || Path::new("/sys/module/nvidia").exists();
    if needs_workaround(nvidia, env::var_os(DMABUF).as_deref()) {
        env::set_var(DMABUF, "1");
        eprintln!("NVIDIA detected: setting {DMABUF}=1 for WebKitGTK compatibility");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_only_for_nvidia() {
        assert!(needs_workaround(true, None));
        assert!(!needs_workaround(false, None));
    }

    #[test]
    fn respect_explicit_settings() {
        for nvidia in [false, true] {
            for value in ["0", "1", ""] {
                assert!(!needs_workaround(nvidia, Some(OsStr::new(value))));
            }
        }
    }
}
