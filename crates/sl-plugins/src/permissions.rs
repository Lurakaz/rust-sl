//! `permissions.toml`: the plugin permissions of each group of the Remote Admin config.
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

const TEMPLATE: &str = "\
# The plugin permissions of each group of config_remoteadmin.txt.
# [default] is for everybody. A star covers everything that starts like the text before it.

[default]
permissions = []

[owner]
permissions = [\"*\"]

[admin]
inherits = [\"moderator\"]
permissions = []

[moderator]
permissions = []
";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Group {
    inherits: Vec<String>,
    permissions: Vec<String>,
}

#[derive(Default)]
pub struct Permissions(HashMap<String, Group>);
impl Permissions {
    /// Reads the file, and writes an example if there is none.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::write(path, TEMPLATE).map_err(|e| e.to_string())?;
                TEMPLATE.into()
            }
            Err(e) => return Err(e.to_string()),
        };
        toml::from_str(&text).map(Self).map_err(|e| e.to_string())
    }
    pub fn allows(&self, group: Option<&str>, permission: &str) -> bool {
        // Groups that inherit each other must not go around forever.
        let mut names: Vec<&str> = std::iter::once("default").chain(group).collect();
        let mut i = 0;
        while let Some(name) = names.get(i) {
            i += 1;
            let Some(group) = self.0.get(*name) else { continue };
            if group.permissions.iter().any(|p| matches(p, permission)) {
                return true;
            }
            for parent in &group.inherits {
                if !names.contains(&parent.as_str()) {
                    names.push(parent);
                }
            }
        }
        false
    }
}
fn matches(rule: &str, permission: &str) -> bool {
    match rule.strip_suffix('*') {
        Some(start) => permission.get(..start.len()).is_some_and(|p| p.eq_ignore_ascii_case(start)),
        None => rule.eq_ignore_ascii_case(permission),
    }
}

#[test]
fn groups_inherit_and_stars_match() {
    let permissions: HashMap<String, Group> = toml::from_str(
        r#"
        [default]
        permissions = ["help.use"]
        [admin]
        inherits = ["moderator"]
        permissions = ["Map.*"]
        [moderator]
        inherits = ["admin"]
        permissions = ["kick"]
        [owner]
        permissions = ["*"]
        "#,
    )
    .unwrap();
    let p = Permissions(permissions);
    assert!(p.allows(None, "help.use") && p.allows(Some("nobody"), "help.use"));
    assert!(p.allows(Some("admin"), "map.lights") && !p.allows(Some("admin"), "maps"));
    assert!(p.allows(Some("admin"), "kick") && p.allows(Some("moderator"), "map.lights"));
    assert!(!p.allows(None, "kick") && p.allows(Some("owner"), "kick"));
    assert!(toml::from_str::<HashMap<String, Group>>(TEMPLATE).is_ok());
}
