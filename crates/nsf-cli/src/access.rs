//! The `acl` command: who may do what in a database.

use nsf_core::{AccessControlList, AclEntry};
use serde_json::{json, Value};

use crate::attachments::printable;

/// The rights that Notes also shows, with their names here.
fn rights(entry: &AclEntry) -> Vec<&'static str> {
    let all = [
        (entry.may_create, "create"),
        (entry.may_delete, "delete"),
        (entry.may_replicate, "replicate"),
        (entry.may_create_personal_agents, "personal-agents"),
        (entry.may_create_personal_folders, "personal-folders"),
        (entry.may_create_shared_folders, "shared-folders"),
        (entry.may_create_scripts, "scripts"),
        (entry.may_read_public, "read-public"),
        (entry.may_write_public, "write-public"),
        (entry.is_administration_server, "administration-server"),
        (entry.changes_names, "changes-names"),
    ];
    let given = all.into_iter().filter(|(given, _)| *given);
    given.map(|(_, name)| name).collect()
}

pub fn lines(list: &AccessControlList) -> Vec<String> {
    let mut lines = vec![format!(
        "enforced on all replicas: {}; highest access from the web: {}",
        if list.uniform { "yes" } else { "no" },
        list.web.label()
    )];
    if !list.roles.is_empty() {
        lines.push(format!("roles: {}", printable(&list.roles.join(", "))));
    }
    for entry in [&list.default].into_iter().chain(&list.entries) {
        let mut line = format!(
            "{:<10} {:<12} {}",
            entry.level.label(),
            entry.kind.label(),
            printable(&entry.name)
        );
        if !entry.roles.is_empty() {
            line += &format!(" [{}]", printable(&entry.roles.join(", ")));
        }
        lines.push(format!("{line} ({})", rights(entry).join(", ")));
    }
    if !list.history.is_empty() {
        lines.push("history:".into());
        let history = list.history.iter();
        lines.extend(history.map(|line| format!("  {}", printable(line))));
    }
    lines
}

pub fn json(list: &AccessControlList) -> Value {
    let entries = [&list.default].into_iter().chain(&list.entries).map(|e| {
        json!({
            "name": e.name,
            "level": e.level.label(),
            "kind": e.kind.label(),
            "roles": e.roles,
            "rights": rights(e),
        })
    });
    json!({
        "enforced": list.uniform,
        "web": list.web.label(),
        "roles": list.roles,
        "entries": entries.collect::<Vec<_>>(),
        "history": list.history,
    })
}
