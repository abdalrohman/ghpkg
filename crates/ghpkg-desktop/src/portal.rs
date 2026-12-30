//! Read-only XDG Desktop Portal color-scheme query over session D-Bus.

use zbus::Connection;
use zbus::zvariant::OwnedValue;

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const APPEARANCE_NS: &str = "org.freedesktop.appearance";
const COLOR_SCHEME_KEY: &str = "color-scheme";

/// System color-scheme preference reported by `org.freedesktop.portal.Settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SystemColorScheme {
    /// No preference reported, or portal unavailable.
    #[default]
    NoPreference,
    /// Desktop prefers a dark theme (`color-scheme == 1`).
    PreferDark,
    /// Desktop prefers a light theme (`color-scheme == 2`).
    PreferLight,
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait PortalSettings {
    fn read_one(&self, namespace: &str, key: &str) -> zbus::Result<OwnedValue>;
}

/// Queries the XDG Desktop Portal for `org.freedesktop.appearance.color-scheme`.
///
/// Falls back to [`SystemColorScheme::NoPreference`] if session D-Bus or the
/// settings portal is unavailable so headless or minimal sessions never fail.
pub async fn read_system_color_scheme() -> SystemColorScheme {
    let Ok(conn) = Connection::session().await else {
        return SystemColorScheme::NoPreference;
    };
    let Ok(proxy) = PortalSettingsProxy::builder(&conn)
        .destination(PORTAL_BUS)
        .and_then(|b| b.path(PORTAL_PATH))
    else {
        return SystemColorScheme::NoPreference;
    };
    let Ok(proxy) = proxy.build().await else {
        return SystemColorScheme::NoPreference;
    };
    let Ok(value) = proxy.read_one(APPEARANCE_NS, COLOR_SCHEME_KEY).await else {
        return SystemColorScheme::NoPreference;
    };
    decode_color_scheme(&value)
}

fn decode_color_scheme(value: &OwnedValue) -> SystemColorScheme {
    if let Ok(code) = u32::try_from(value) {
        return code_to_scheme(code);
    }
    if let Ok(inner) = <zbus::zvariant::Value<'_>>::try_from(value)
        && let Ok(code) = u32::try_from(&inner)
    {
        return code_to_scheme(code);
    }
    SystemColorScheme::NoPreference
}

fn code_to_scheme(code: u32) -> SystemColorScheme {
    match code {
        1 => SystemColorScheme::PreferDark,
        2 => SystemColorScheme::PreferLight,
        _ => SystemColorScheme::NoPreference,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn decodes_portal_color_scheme_codes() {
        let dark = OwnedValue::from(1_u32);
        let light = OwnedValue::from(2_u32);
        let none = OwnedValue::from(0_u32);
        let other = OwnedValue::from(9_u32);
        assert_eq!(decode_color_scheme(&dark), SystemColorScheme::PreferDark);
        assert_eq!(decode_color_scheme(&light), SystemColorScheme::PreferLight);
        assert_eq!(decode_color_scheme(&none), SystemColorScheme::NoPreference);
        assert_eq!(decode_color_scheme(&other), SystemColorScheme::NoPreference);

        let wrapped = Value::from(1_u32)
            .try_to_owned()
            .unwrap_or_else(|_| OwnedValue::from(0_u32));
        assert_eq!(decode_color_scheme(&wrapped), SystemColorScheme::PreferDark);
    }
}
