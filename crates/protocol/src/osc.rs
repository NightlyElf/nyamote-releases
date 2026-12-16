//! VRChat OSC conventions.

/// VRChat listens here for input.
pub const VRCHAT_IN_PORT: u16 = 9000;
/// VRChat sends here when OSCQuery finds no other listener.
pub const VRCHAT_OUT_PORT: u16 = 9001;

pub const PARAM_PREFIX: &str = "/avatar/parameters/";
pub const AVATAR_CHANGE: &str = "/avatar/change";

/// mDNS service type of an OSCQuery HTTP server.
pub const OSCQUERY_SERVICE: &str = "_oscjson._tcp.local.";
/// mDNS service type of an OSC UDP receiver.
pub const OSC_SERVICE: &str = "_osc._udp.local.";
/// VRChat names its OSCQuery service `VRChat-Client-XXXXXX`.
pub const VRCHAT_SERVICE_PREFIX: &str = "VRChat-Client-";

pub fn param_address(name: &str) -> String {
    format!("{PARAM_PREFIX}{name}")
}

/// `/avatar/parameters/Hat` → `Hat`. Other addresses → `None`.
pub fn param_name(address: &str) -> Option<&str> {
    address.strip_prefix(PARAM_PREFIX).filter(|n| !n.is_empty())
}

/// A VRChat avatar id: `avtr_` followed by a UUID.
pub fn is_avatar_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("avtr_") else { return false };
    rest.len() == 36
        && rest.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(param_address("Hat"), "/avatar/parameters/Hat");
        assert_eq!(param_name("/avatar/parameters/Nyamote/PanelLock"), Some("Nyamote/PanelLock"));
        assert_eq!(param_name("/avatar/change"), None);
        assert_eq!(param_name("/avatar/parameters/"), None);
    }

    #[test]
    fn avatar_ids() {
        assert!(is_avatar_id("avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab"));
        assert!(!is_avatar_id("avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890a"));
        assert!(!is_avatar_id("usr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab"));
        assert!(!is_avatar_id("avtr_3e1f0c2a_7b31-4d6e-9a0b-1234567890ab"));
    }
}
