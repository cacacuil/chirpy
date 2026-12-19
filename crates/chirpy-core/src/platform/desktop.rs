//! What the Linux desktop says about itself.

/// Whether the session runs GNOME, by `XDG_CURRENT_DESKTOP`.
pub fn is_gnome() -> bool {
    names_gnome(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
}

/// Whether `desktops`, a colon-separated `XDG_CURRENT_DESKTOP` value such as
/// `ubuntu:GNOME`, names GNOME.
fn names_gnome(desktops: Option<&str>) -> bool {
    desktops.is_some_and(|desktops| {
        desktops
            .split(':')
            .any(|name| name.trim().eq_ignore_ascii_case("GNOME"))
    })
}

/// A string setting such as `("org.gnome.desktop.interface", "clock-format")`,
/// read through the desktop portal, which answers inside a Flatpak too.
///
/// `None` off Linux, without a session bus or portal, or when the portal
/// lacks the key. The call gives up after half a second, so a portal still
/// starting cannot hold the caller up.
pub fn setting(namespace: &str, key: &str) -> Option<String> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        portal::read_string(namespace, key)
    }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        let _ = (namespace, key);
        None
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod portal {
    use std::time::Duration;

    use zbus::blocking::{Proxy, connection};
    use zbus::zvariant::{OwnedValue, Value};

    pub(super) fn read_string(namespace: &str, key: &str) -> Option<String> {
        let connection = connection::Builder::session()
            .ok()?
            .method_timeout(Duration::from_millis(500))
            .build()
            .ok()?;
        let proxy = Proxy::new(
            &connection,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .ok()?;
        // Portal version 2 has `ReadOne`; older ones only `Read`, which wraps
        // the value in one more variant.
        let value: OwnedValue = proxy
            .call("ReadOne", &(namespace, key))
            .or_else(|_| proxy.call("Read", &(namespace, key)))
            .ok()?;
        string(&value)
    }

    pub(super) fn string(value: &Value<'_>) -> Option<String> {
        match value {
            Value::Str(text) => Some(text.as_str().to_owned()),
            Value::Value(inner) => string(inner),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_is_found_in_a_list_of_desktops() {
        assert!(names_gnome(Some("ubuntu:GNOME")));
        assert!(names_gnome(Some("gnome")));
        assert!(!names_gnome(Some("KDE")));
        assert!(!names_gnome(None));
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    #[test]
    fn a_portal_value_is_unwrapped_from_its_variants() {
        use zbus::zvariant::Value;
        let wrapped = Value::Value(Box::new(Value::from("24h")));
        assert_eq!(portal::string(&wrapped).as_deref(), Some("24h"));
        assert_eq!(portal::string(&Value::from(3u32)), None);
    }
}
