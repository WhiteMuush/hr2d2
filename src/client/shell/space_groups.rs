use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::WorkspaceEntry;
use crate::api::schema::AgentStatus;
use crate::protocol::ClientShellSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SpaceRow {
    Workspace {
        entry: WorkspaceEntry,
        grouped: bool,
    },
    GroupHeader {
        group: usize,
        members: usize,
        status: Option<AgentStatus>,
    },
}

// Worktree nesting is already resolved in `entries`: a parent and its children move as one block.
pub(super) fn arrange(
    snapshot: &ClientShellSnapshot,
    entries: &[WorkspaceEntry],
    groups: &SpaceGroups,
    status_of: impl Fn(&WorkspaceEntry) -> AgentStatus,
) -> Vec<SpaceRow> {
    let mut blocks: Vec<&[WorkspaceEntry]> = Vec::new();
    let mut start = 0;
    for (position, entry) in entries.iter().enumerate() {
        if position > start && !entry.indented {
            blocks.push(&entries[start..position]);
            start = position;
        }
    }
    if start < entries.len() {
        blocks.push(&entries[start..]);
    }
    let block_groups = blocks
        .iter()
        .map(|block| {
            block
                .first()
                .and_then(|entry| snapshot.workspaces.get(entry.index))
                .and_then(|workspace| groups.group_of(&workspace.workspace_id))
        })
        .collect::<Vec<_>>();
    let mut rows = Vec::with_capacity(entries.len() + groups.groups.len());
    for (block, _) in blocks
        .iter()
        .zip(&block_groups)
        .filter(|(_, group)| group.is_none())
    {
        rows.extend(block.iter().map(|entry| SpaceRow::Workspace {
            entry: *entry,
            grouped: false,
        }));
    }
    for (group_index, group) in groups.groups.iter().enumerate() {
        let members = blocks
            .iter()
            .zip(&block_groups)
            .filter(|(_, block_group)| **block_group == Some(group.name.as_str()))
            .map(|(block, _)| block)
            .collect::<Vec<_>>();
        let status = members
            .iter()
            .flat_map(|block| block.iter())
            .map(&status_of)
            .max_by_key(|status| super::status_priority(*status));
        rows.push(SpaceRow::GroupHeader {
            group: group_index,
            members: members.len(),
            status,
        });
        for block in members {
            let focused = block.iter().any(|entry| {
                snapshot
                    .workspaces
                    .get(entry.index)
                    .is_some_and(|workspace| workspace.focused)
            });
            if group.collapsed && !focused {
                continue;
            }
            rows.extend(block.iter().map(|entry| SpaceRow::Workspace {
                entry: *entry,
                grouped: true,
            }));
        }
    }
    rows
}

fn workspace_ids(snapshot: &ClientShellSnapshot) -> HashSet<&str> {
    snapshot
        .workspaces
        .iter()
        .map(|workspace| workspace.workspace_id.as_str())
        .collect()
}

pub(super) fn workspace_entries_of(rows: &[SpaceRow]) -> Vec<WorkspaceEntry> {
    rows.iter()
        .filter_map(|row| match row {
            SpaceRow::Workspace { entry, .. } => Some(*entry),
            SpaceRow::GroupHeader { .. } => None,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SpaceGroup {
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) collapsed: bool,
    #[serde(default)]
    pub(super) members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct SpaceGroups {
    groups: Vec<SpaceGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SpaceGroupError {
    EmptyName,
    DuplicateName,
    UnknownGroup,
}

impl SpaceGroups {
    pub(super) fn from_saved(saved: Vec<SpaceGroup>) -> Self {
        let mut groups = Self::default();
        let mut seen_members = HashSet::new();
        for group in saved {
            let Ok(name) = groups.create(&group.name) else {
                continue;
            };
            let Some(target) = groups.find_mut(&name) else {
                continue;
            };
            target.collapsed = group.collapsed;
            for member in group.members {
                if seen_members.insert(member.clone()) {
                    target.members.push(member);
                }
            }
        }
        groups
    }

    pub(super) fn to_saved(&self) -> Vec<SpaceGroup> {
        self.groups.clone()
    }

    pub(super) fn groups(&self) -> &[SpaceGroup] {
        &self.groups
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.groups.iter().map(|group| group.name.clone()).collect()
    }

    pub(super) fn group_of(&self, workspace_id: &str) -> Option<&str> {
        self.groups
            .iter()
            .find(|group| group.members.iter().any(|member| member == workspace_id))
            .map(|group| group.name.as_str())
    }

    pub(super) fn is_collapsed(&self, name: &str) -> bool {
        self.find(name).is_some_and(|group| group.collapsed)
    }

    pub(super) fn create(&mut self, name: &str) -> Result<String, SpaceGroupError> {
        let name = self.available_name(name, None)?;
        self.groups.push(SpaceGroup {
            name: name.clone(),
            collapsed: false,
            members: Vec::new(),
        });
        Ok(name)
    }

    pub(super) fn assign(&mut self, workspace_id: &str, name: &str) -> Result<(), SpaceGroupError> {
        if self.find(name).is_none() {
            return Err(SpaceGroupError::UnknownGroup);
        }
        self.unassign(workspace_id);
        if let Some(group) = self.find_mut(name) {
            group.members.push(workspace_id.to_owned());
        }
        Ok(())
    }

    pub(super) fn unassign(&mut self, workspace_id: &str) -> bool {
        let mut changed = false;
        for group in &mut self.groups {
            let before = group.members.len();
            group.members.retain(|member| member != workspace_id);
            changed |= group.members.len() != before;
        }
        changed
    }

    pub(super) fn rename(&mut self, old: &str, new: &str) -> Result<String, SpaceGroupError> {
        if self.find(old).is_none() {
            return Err(SpaceGroupError::UnknownGroup);
        }
        let name = self.available_name(new, Some(old))?;
        if let Some(group) = self.find_mut(old) {
            group.name = name.clone();
        }
        Ok(name)
    }

    pub(super) fn delete(&mut self, name: &str) -> bool {
        let before = self.groups.len();
        self.groups.retain(|group| group.name != name);
        self.groups.len() != before
    }

    pub(super) fn move_group(&mut self, name: &str, delta: isize) -> bool {
        let Some(from) = self.position(name) else {
            return false;
        };
        let last = self.groups.len().saturating_sub(1) as isize;
        let to = (from as isize).saturating_add(delta).clamp(0, last) as usize;
        if to == from {
            return false;
        }
        let group = self.groups.remove(from);
        self.groups.insert(to, group);
        true
    }

    pub(super) fn toggle_collapsed(&mut self, name: &str) -> bool {
        let Some(group) = self.find_mut(name) else {
            return false;
        };
        group.collapsed = !group.collapsed;
        true
    }

    // Same boot only: a fresh connection or restarted server may not have restored everything yet.
    pub(super) fn workspaces_changed(
        previous: Option<&ClientShellSnapshot>,
        next: &ClientShellSnapshot,
    ) -> bool {
        previous.is_some_and(|previous| {
            previous.boot_id == next.boot_id && workspace_ids(previous) != workspace_ids(next)
        })
    }

    pub(super) fn reconcile(
        &mut self,
        previous: Option<&ClientShellSnapshot>,
        next: &ClientShellSnapshot,
    ) -> bool {
        let Some(previous) = previous.filter(|_| Self::workspaces_changed(previous, next)) else {
            return false;
        };
        let previous_ids = workspace_ids(previous);
        let next_ids = workspace_ids(next);
        // Read before removals: the focused space may close in this same snapshot.
        let inherited = previous
            .workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .and_then(|workspace| self.displayed_group_of(previous, workspace))
            .map(str::to_owned);
        let mut changed = false;
        for removed in previous_ids.difference(&next_ids) {
            changed |= self.unassign(removed);
        }
        for added in next.workspaces.iter().filter(|workspace| {
            !previous_ids.contains(workspace.workspace_id.as_str())
                && !workspace
                    .worktree
                    .as_ref()
                    .is_some_and(|worktree| worktree.is_linked_worktree)
        }) {
            let current = self.group_of(&added.workspace_id).map(str::to_owned);
            if current == inherited {
                continue;
            }
            match inherited.as_deref() {
                Some(name) => changed |= self.assign(&added.workspace_id, name).is_ok(),
                None => changed |= self.unassign(&added.workspace_id),
            }
        }
        changed
    }

    // A linked worktree is drawn inside its parent's group.
    fn displayed_group_of(
        &self,
        snapshot: &ClientShellSnapshot,
        workspace: &crate::protocol::ClientShellWorkspace,
    ) -> Option<&str> {
        let Some(worktree) = workspace
            .worktree
            .as_ref()
            .filter(|worktree| worktree.is_linked_worktree)
        else {
            return self.group_of(&workspace.workspace_id);
        };
        snapshot
            .workspaces
            .iter()
            .find(|candidate| {
                candidate
                    .worktree
                    .as_ref()
                    .is_some_and(|parent| parent.key == worktree.key && !parent.is_linked_worktree)
            })
            .and_then(|parent| self.group_of(&parent.workspace_id))
    }

    fn available_name(
        &self,
        name: &str,
        renaming: Option<&str>,
    ) -> Result<String, SpaceGroupError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(SpaceGroupError::EmptyName);
        }
        if renaming != Some(name) && self.find(name).is_some() {
            return Err(SpaceGroupError::DuplicateName);
        }
        Ok(name.to_owned())
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.groups.iter().position(|group| group.name == name)
    }

    fn find(&self, name: &str) -> Option<&SpaceGroup> {
        self.groups.iter().find(|group| group.name == name)
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut SpaceGroup> {
        self.groups.iter_mut().find(|group| group.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ClientShellWorkspace, ClientShellWorktree};

    fn workspace(id: &str, focused: bool) -> ClientShellWorkspace {
        let mut workspace = crate::client::shell::tests::snapshot().workspaces[0].clone();
        workspace.workspace_id = id.into();
        workspace.label = id.into();
        workspace.focused = focused;
        workspace
    }

    fn snapshot_with(boot_id: &str, workspaces: Vec<ClientShellWorkspace>) -> ClientShellSnapshot {
        let mut snapshot = crate::client::shell::tests::snapshot();
        snapshot.boot_id = boot_id.into();
        snapshot.focused_workspace_id = workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .map(|workspace| workspace.workspace_id.clone());
        snapshot.workspaces = workspaces;
        snapshot
    }

    fn groups_with(entries: &[(&str, &[&str])]) -> SpaceGroups {
        let mut groups = SpaceGroups::default();
        for (name, members) in entries {
            groups.create(name).expect("create group");
            for member in *members {
                groups.assign(member, name).expect("assign member");
            }
        }
        groups
    }

    fn entry(index: usize, indented: bool) -> WorkspaceEntry {
        WorkspaceEntry {
            index,
            indented,
            last_child: indented,
        }
    }

    fn status_of(snapshot: &ClientShellSnapshot) -> impl Fn(&WorkspaceEntry) -> AgentStatus + '_ {
        |entry| snapshot.workspaces[entry.index].agent_status
    }

    fn row(entry: WorkspaceEntry, grouped: bool) -> SpaceRow {
        SpaceRow::Workspace { entry, grouped }
    }

    #[test]
    fn arrange_without_groups_is_identity() {
        let snapshot = snapshot_with(
            "boot-1",
            vec![
                workspace("w1", true),
                workspace("w2", false),
                workspace("w3", false),
            ],
        );
        let entries = [entry(0, false), entry(1, false), entry(2, false)];
        let rows = arrange(
            &snapshot,
            &entries,
            &SpaceGroups::default(),
            status_of(&snapshot),
        );
        assert_eq!(rows, entries.map(|entry| row(entry, false)));
    }

    #[test]
    fn arrange_puts_ungrouped_first_then_groups_in_order() {
        let snapshot = snapshot_with(
            "boot-1",
            vec![
                workspace("w1", true),
                workspace("w2", false),
                workspace("w3", false),
                workspace("w4", false),
            ],
        );
        let groups = groups_with(&[("SOC", &["w4", "w1"]), ("Perso", &["w3"])]);
        let entries = [
            entry(0, false),
            entry(1, false),
            entry(2, false),
            entry(3, false),
        ];
        let rows = arrange(&snapshot, &entries, &groups, status_of(&snapshot));
        assert_eq!(
            rows,
            vec![
                row(entries[1], false),
                SpaceRow::GroupHeader {
                    group: 0,
                    members: 2,
                    status: Some(AgentStatus::Idle),
                },
                row(entries[0], true),
                row(entries[3], true),
                SpaceRow::GroupHeader {
                    group: 1,
                    members: 1,
                    status: Some(AgentStatus::Idle),
                },
                row(entries[2], true),
            ]
        );
    }

    #[test]
    fn arrange_keeps_worktree_blocks_together() {
        let snapshot = snapshot_with(
            "boot-1",
            vec![
                workspace("w1", true),
                workspace("w2", false),
                workspace("w3", false),
            ],
        );
        let groups = groups_with(&[("SOC", &["w1"])]);
        let entries = [entry(0, false), entry(1, true), entry(2, false)];
        let rows = arrange(&snapshot, &entries, &groups, status_of(&snapshot));
        assert_eq!(
            rows,
            vec![
                row(entries[2], false),
                SpaceRow::GroupHeader {
                    group: 0,
                    members: 1,
                    status: Some(AgentStatus::Idle),
                },
                row(entries[0], true),
                row(entries[1], true),
            ]
        );
    }

    #[test]
    fn arrange_collapsed_group_shows_only_focused_block() {
        let snapshot = snapshot_with(
            "boot-1",
            vec![workspace("w1", false), workspace("w2", true)],
        );
        let mut groups = groups_with(&[("SOC", &["w1", "w2"])]);
        groups.toggle_collapsed("SOC");
        let entries = [entry(0, false), entry(1, false)];
        let rows = arrange(&snapshot, &entries, &groups, status_of(&snapshot));
        assert_eq!(
            rows,
            vec![
                SpaceRow::GroupHeader {
                    group: 0,
                    members: 2,
                    status: Some(AgentStatus::Idle),
                },
                row(entries[1], true),
            ]
        );
    }

    #[test]
    fn arrange_empty_group_has_header_only() {
        let snapshot = snapshot_with("boot-1", vec![workspace("w1", true)]);
        let groups = groups_with(&[("Empty", &[])]);
        let entries = [entry(0, false)];
        let rows = arrange(&snapshot, &entries, &groups, status_of(&snapshot));
        assert_eq!(
            rows,
            vec![
                row(entries[0], false),
                SpaceRow::GroupHeader {
                    group: 0,
                    members: 0,
                    status: None,
                },
            ]
        );
    }

    #[test]
    fn arrange_header_reports_most_urgent_status() {
        let mut blocked = workspace("w2", false);
        blocked.agent_status = AgentStatus::Blocked;
        let snapshot = snapshot_with("boot-1", vec![workspace("w1", true), blocked]);
        let groups = groups_with(&[("SOC", &["w1", "w2"])]);
        let entries = [entry(0, false), entry(1, false)];
        let rows = arrange(&snapshot, &entries, &groups, status_of(&snapshot));
        assert!(matches!(
            rows[0],
            SpaceRow::GroupHeader {
                status: Some(AgentStatus::Blocked),
                ..
            }
        ));
    }

    #[test]
    fn workspace_entries_of_skips_headers() {
        let rows = vec![
            row(entry(1, false), false),
            SpaceRow::GroupHeader {
                group: 0,
                members: 1,
                status: None,
            },
            row(entry(0, false), true),
        ];
        assert_eq!(
            workspace_entries_of(&rows),
            vec![entry(1, false), entry(0, false)]
        );
    }

    #[test]
    fn create_trims_and_rejects_empty_or_duplicate() {
        let mut groups = SpaceGroups::default();
        assert_eq!(groups.create("  SOC "), Ok("SOC".to_string()));
        assert_eq!(groups.create("   "), Err(SpaceGroupError::EmptyName));
        assert_eq!(groups.create("SOC"), Err(SpaceGroupError::DuplicateName));
        assert_eq!(groups.create("soc"), Ok("soc".to_string()));
        assert_eq!(groups.names(), ["SOC", "soc"]);
    }

    #[test]
    fn assign_is_exclusive_and_idempotent() {
        let mut groups = groups_with(&[("SOC", &[]), ("Perso", &[])]);
        groups.assign("w1", "SOC").expect("assign");
        groups.assign("w1", "SOC").expect("assign again");
        assert_eq!(groups.groups()[0].members, ["w1"]);
        groups.assign("w1", "Perso").expect("reassign");
        assert!(groups.groups()[0].members.is_empty());
        assert_eq!(groups.group_of("w1"), Some("Perso"));
    }

    #[test]
    fn assign_to_unknown_group_fails() {
        let mut groups = SpaceGroups::default();
        assert_eq!(
            groups.assign("w1", "missing"),
            Err(SpaceGroupError::UnknownGroup)
        );
        assert_eq!(groups.group_of("w1"), None);
    }

    #[test]
    fn unassign_reports_whether_anything_changed() {
        let mut groups = groups_with(&[("SOC", &["w1"])]);
        assert!(groups.unassign("w1"));
        assert!(!groups.unassign("w1"));
        assert_eq!(groups.group_of("w1"), None);
    }

    #[test]
    fn rename_keeps_members_and_rejects_conflicts() {
        let mut groups = groups_with(&[("SOC", &["w1"]), ("Perso", &[])]);
        assert_eq!(groups.rename("SOC", " Cyber "), Ok("Cyber".to_string()));
        assert_eq!(groups.group_of("w1"), Some("Cyber"));
        assert_eq!(
            groups.rename("Cyber", "Perso"),
            Err(SpaceGroupError::DuplicateName)
        );
        assert_eq!(groups.rename("Cyber", " "), Err(SpaceGroupError::EmptyName));
        assert_eq!(groups.rename("Cyber", "Cyber"), Ok("Cyber".to_string()));
        assert_eq!(
            groups.rename("missing", "Other"),
            Err(SpaceGroupError::UnknownGroup)
        );
    }

    #[test]
    fn delete_releases_members() {
        let mut groups = groups_with(&[("SOC", &["w1", "w2"])]);
        assert!(groups.delete("SOC"));
        assert!(!groups.delete("SOC"));
        assert_eq!(groups.group_of("w1"), None);
        assert!(groups.names().is_empty());
    }

    #[test]
    fn move_group_reorders_and_clamps() {
        let mut groups = groups_with(&[("A", &[]), ("B", &[]), ("C", &[])]);
        assert!(groups.move_group("C", -1));
        assert_eq!(groups.names(), ["A", "C", "B"]);
        assert!(!groups.move_group("A", -1));
        assert!(groups.move_group("A", 5));
        assert_eq!(groups.names(), ["C", "B", "A"]);
        assert!(!groups.move_group("missing", 1));
    }

    #[test]
    fn toggle_collapsed_flips_known_group_only() {
        let mut groups = groups_with(&[("SOC", &[])]);
        assert!(!groups.is_collapsed("SOC"));
        assert!(groups.toggle_collapsed("SOC"));
        assert!(groups.is_collapsed("SOC"));
        assert!(groups.toggle_collapsed("SOC"));
        assert!(!groups.is_collapsed("SOC"));
        assert!(!groups.toggle_collapsed("missing"));
    }

    #[test]
    fn from_saved_sanitizes_names_and_members() {
        let saved = vec![
            SpaceGroup {
                name: " SOC ".into(),
                collapsed: true,
                members: vec!["w1".into(), "w1".into(), "w2".into()],
            },
            SpaceGroup {
                name: "".into(),
                collapsed: false,
                members: vec!["w3".into()],
            },
            SpaceGroup {
                name: "SOC".into(),
                collapsed: false,
                members: vec!["w4".into()],
            },
            SpaceGroup {
                name: "Perso".into(),
                collapsed: false,
                members: vec!["w2".into(), "w5".into()],
            },
        ];
        let groups = SpaceGroups::from_saved(saved);
        assert_eq!(
            groups.to_saved(),
            vec![
                SpaceGroup {
                    name: "SOC".into(),
                    collapsed: true,
                    members: vec!["w1".into(), "w2".into()],
                },
                SpaceGroup {
                    name: "Perso".into(),
                    collapsed: false,
                    members: vec!["w5".into()],
                },
            ]
        );
    }

    #[test]
    fn reconcile_ignores_first_snapshot_and_new_boot() {
        let mut groups = groups_with(&[("SOC", &["w1", "gone"])]);
        let first = snapshot_with("boot-1", vec![workspace("w1", true)]);
        assert!(!groups.reconcile(None, &first));
        let restarted = snapshot_with("boot-2", vec![workspace("w9", true)]);
        assert!(!groups.reconcile(Some(&first), &restarted));
        assert_eq!(groups.groups()[0].members, ["w1", "gone"]);
    }

    #[test]
    fn reconcile_forgets_closed_workspaces() {
        let mut groups = groups_with(&[("SOC", &["w1", "w2"])]);
        let before = snapshot_with(
            "boot-1",
            vec![workspace("w1", true), workspace("w2", false)],
        );
        let after = snapshot_with("boot-1", vec![workspace("w1", true)]);
        assert!(groups.reconcile(Some(&before), &after));
        assert_eq!(groups.groups()[0].members, ["w1"]);
    }

    #[test]
    fn reconcile_new_workspace_inherits_focused_group() {
        let mut groups = groups_with(&[("SOC", &["w1"])]);
        let before = snapshot_with("boot-1", vec![workspace("w1", true)]);
        let after = snapshot_with(
            "boot-1",
            vec![workspace("w1", false), workspace("w2", true)],
        );
        assert!(groups.reconcile(Some(&before), &after));
        assert_eq!(groups.group_of("w2"), Some("SOC"));
    }

    #[test]
    fn reconcile_new_workspace_clears_stale_membership_when_focused_is_ungrouped() {
        let mut groups = groups_with(&[("SOC", &["w2"])]);
        let before = snapshot_with("boot-1", vec![workspace("w1", true)]);
        let after = snapshot_with(
            "boot-1",
            vec![workspace("w1", false), workspace("w2", true)],
        );
        assert!(groups.reconcile(Some(&before), &after));
        assert_eq!(groups.group_of("w2"), None);
    }

    fn linked_child(id: &str, key: &str, focused: bool) -> ClientShellWorkspace {
        let mut child = workspace(id, focused);
        child.worktree = Some(ClientShellWorktree {
            key: key.into(),
            label: key.into(),
            is_linked_worktree: true,
        });
        child
    }

    fn repo_parent(id: &str, key: &str, focused: bool) -> ClientShellWorkspace {
        let mut parent = workspace(id, focused);
        parent.worktree = Some(ClientShellWorktree {
            key: key.into(),
            label: key.into(),
            is_linked_worktree: false,
        });
        parent
    }

    #[test]
    fn reconcile_inherits_parent_group_when_a_linked_worktree_was_focused() {
        let mut groups = groups_with(&[("SOC", &["w1"])]);
        let before = snapshot_with(
            "boot-1",
            vec![
                repo_parent("w1", "repo", false),
                linked_child("w2", "repo", true),
            ],
        );
        let mut after = before.clone();
        after.workspaces.push(workspace("w4", false));
        assert!(groups.reconcile(Some(&before), &after));
        assert_eq!(groups.group_of("w4"), Some("SOC"));
    }

    #[test]
    fn reconcile_inherits_from_a_focused_space_closed_in_the_same_snapshot() {
        let mut groups = groups_with(&[("SOC", &["w1"])]);
        let before = snapshot_with(
            "boot-1",
            vec![workspace("w1", true), workspace("w2", false)],
        );
        let after = snapshot_with(
            "boot-1",
            vec![workspace("w2", false), workspace("w3", true)],
        );
        assert!(groups.reconcile(Some(&before), &after));
        assert_eq!(groups.group_of("w3"), Some("SOC"));
        assert_eq!(groups.group_of("w1"), None);
    }

    #[test]
    fn reconcile_skips_linked_worktrees() {
        let mut groups = groups_with(&[("SOC", &["w1"])]);
        let before = snapshot_with("boot-1", vec![workspace("w1", true)]);
        let mut child = workspace("w2", false);
        child.worktree = Some(ClientShellWorktree {
            key: "repo".into(),
            label: "repo".into(),
            is_linked_worktree: true,
        });
        let after = snapshot_with("boot-1", vec![workspace("w1", true), child]);
        assert!(!groups.reconcile(Some(&before), &after));
        assert_eq!(groups.group_of("w2"), None);
    }
}
