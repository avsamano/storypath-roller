//! Who counts as a Storyguide.
//!
//! A person is a campaign channel's SG when the channel's own permissions allow them Manage Threads, directly or
//! through one of their roles. Server-wide permissions, including Administrator, don't count, so admins aren't SGs
//! in every game.

use serde_json::Value;

const MANAGE_THREADS: u64 = 1 << 34;

/// A channel's own setting for Manage Threads, for one role or person. Settings that don't mention it are left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub target: i64,
    pub role: bool,
    pub allow: bool,
}

impl Grant {
    /// Read a channel's `permission_overwrites`.
    pub fn list(overwrites: &Value) -> Vec<Self> {
        let bits = |v: &Value| v.as_str().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let read = |o: &Value| {
            let (allow, deny) = (bits(&o["allow"]), bits(&o["deny"]));
            ((allow | deny) & MANAGE_THREADS != 0).then(|| {
                Some(Self {
                    target: o["id"].as_str()?.parse().ok()?,
                    role: o["type"] == 0,
                    allow: allow & MANAGE_THREADS != 0,
                })
            })?
        };
        overwrites
            .as_array()
            .map_or(Vec::new(), |all| all.iter().filter_map(read).collect())
    }
}

/// A setting for one person wins over settings for roles, as in Discord's own rules.
pub fn is_sg(grants: &[Grant], user: i64, roles: &[i64]) -> bool {
    match grants.iter().rfind(|g| !g.role && g.target == user) {
        Some(own) => own.allow,
        None => grants
            .iter()
            .any(|g| g.role && g.allow && roles.contains(&g.target)),
    }
}

/// Mentions for everyone the channel names as SG, for reminders.
pub fn sg_mentions(grants: &[Grant], guild: i64) -> String {
    let named = grants.iter().filter(|g| g.allow && g.target != guild);
    let mention = |g: &Grant| {
        if g.role {
            format!("<@&{}>", g.target)
        } else {
            format!("<@{}>", g.target)
        }
    };
    named.map(mention).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_channels_own_settings_count() {
        let bit = MANAGE_THREADS.to_string();
        let grants = Grant::list(&json!([
            {"id": "10", "type": 0, "allow": bit, "deny": "0"},
            {"id": "11", "type": 0, "allow": "8", "deny": "0"},
            {"id": "12", "type": 0, "allow": "0", "deny": bit},
            {"id": "1", "type": 1, "allow": "0", "deny": bit},
            {"id": "2", "type": 1, "allow": bit, "deny": "0"},
        ]));
        assert_eq!(grants.len(), 4);
        assert!(is_sg(&grants, 5, &[10]));
        assert!(is_sg(&grants, 5, &[12, 10])); // one allowed role is enough
        assert!(!is_sg(&grants, 5, &[11, 12])); // Administrator on the channel isn't Manage Threads
        assert!(!is_sg(&grants, 1, &[10])); // the person's own setting wins
        assert!(is_sg(&grants, 2, &[]));
        assert_eq!(sg_mentions(&grants, 99), "<@&10> <@2>");
    }
}
