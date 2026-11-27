use super::*;

fn temp_preferences_path(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "herdr-space-groups-{name}-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

/// Three single-row spaces: alpha (focused), beta, gamma.
fn three_spaces() -> ClientShellSnapshot {
    let mut projected = snapshot();
    projected.workspaces[0].label = "alpha".into();
    projected.workspaces[0].branch = None;
    for (number, (id, label)) in [("ws_2", "beta"), ("ws_3", "gamma")]
        .into_iter()
        .enumerate()
    {
        let mut workspace = projected.workspaces[0].clone();
        workspace.workspace_id = id.into();
        workspace.label = label.into();
        workspace.number = number + 2;
        workspace.focused = false;
        projected.workspaces.push(workspace);
    }
    projected
}

fn grouped_state(groups: &[(&str, &[&str])]) -> ClientShellState {
    let mut state = ClientShellState::new(ClientShellConfig::from_config(&Config::default()));
    for (name, members) in groups {
        state.space_groups.create(name).expect("create group");
        for member in *members {
            state
                .space_groups
                .assign(member, name)
                .expect("assign workspace");
        }
    }
    state.set_snapshot(Box::new(three_spaces()));
    state.set_pane_surface(surface());
    state
}

fn row_of(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not rendered: {rows:#?}"))
}

fn workspace_hit<'a>(state: &'a ClientShellState, workspace_id: &str) -> Option<&'a WorkspaceHit> {
    state
        .hits
        .workspaces
        .iter()
        .find(|hit| hit.workspace_id == workspace_id)
}

fn focus_target(outcome: &ClientShellInput) -> Option<&str> {
    outcome.actions.iter().find_map(|action| match action {
        ClientShellAction::Endpoint { request, .. } => match &request.method {
            crate::api::schema::Method::WorkspaceFocus(target) => {
                Some(target.workspace_id.as_str())
            }
            _ => None,
        },
        _ => None,
    })
}

#[test]
fn group_header_renders_above_its_members() {
    let mut state = grouped_state(&[("SOC", &["ws_2", "ws_3"])]);
    let frame = state.compose(106, 24).expect("grouped sidebar");
    let rows = frame_rows(&frame);

    let alpha = row_of(&rows, "alpha");
    let header = row_of(&rows, "▾ SOC");
    let beta = row_of(&rows, "beta");
    let gamma = row_of(&rows, "gamma");
    assert!(alpha < header && header < beta && beta < gamma);
    assert_eq!(state.hits.space_group_headers.len(), 1);
    assert_eq!(state.hits.space_group_headers[0].name, "SOC");
    assert_eq!(state.hits.space_group_headers[0].rect.y as usize, header);
    let ungrouped_x = workspace_hit(&state, "ws_1").expect("alpha hit").rect.x;
    let grouped_x = workspace_hit(&state, "ws_2").expect("beta hit").rect.x;
    assert_eq!(grouped_x, ungrouped_x + 2);
}

#[test]
fn collapsed_group_hides_members_and_shows_count() {
    let mut state = grouped_state(&[("SOC", &["ws_2", "ws_3"])]);
    state.space_groups.toggle_collapsed("SOC");
    let frame = state.compose(106, 24).expect("collapsed sidebar");
    let rows = frame_rows(&frame);

    row_of(&rows, "▸ SOC (2)");
    assert!(workspace_hit(&state, "ws_2").is_none());
    assert!(workspace_hit(&state, "ws_3").is_none());
    assert!(!rows.iter().any(|row| row.contains("beta")));
}

#[test]
fn a_blank_row_separates_each_group_but_not_its_members() {
    let mut state = grouped_state(&[("SOC", &["ws_2"]), ("Perso", &["ws_3"])]);
    let frame = state.compose(106, 24).expect("grouped sidebar");
    let rows = frame_rows(&frame);
    let sidebar_row = |index: usize| rows[index].chars().take(20).collect::<String>();

    let alpha = row_of(&rows, "alpha");
    let soc = row_of(&rows, "▾ SOC");
    let beta = row_of(&rows, "beta");
    let perso = row_of(&rows, "▾ Perso");
    assert_eq!(soc, alpha + 2);
    assert!(sidebar_row(alpha + 1).trim().is_empty());
    assert_eq!(beta, soc + 1);
    assert_eq!(perso, beta + 2);
    assert!(sidebar_row(beta + 1).trim().is_empty());
}

#[test]
fn empty_expanded_group_shows_zero_count() {
    let mut state = grouped_state(&[("Perso", &[])]);
    let frame = state.compose(106, 24).expect("grouped sidebar");
    row_of(&frame_rows(&frame), "▾ Perso (0)");
}

#[test]
fn group_headers_are_not_clickable_without_mouse_capture() {
    let mut config = Config::default();
    config.ui.mouse_capture = false;
    let mut state = ClientShellState::new(ClientShellConfig::from_config(&config));
    state.space_groups.create("SOC").expect("create group");
    state.set_snapshot(Box::new(three_spaces()));
    state.set_pane_surface(surface());
    state.compose(106, 24).expect("grouped sidebar");
    assert!(state.hits.space_group_headers.is_empty());
}

#[test]
fn revealing_first_member_keeps_its_group_header_visible() {
    let mut projected = three_spaces();
    for index in 4..=12 {
        let mut workspace = projected.workspaces[1].clone();
        workspace.workspace_id = format!("ws_{index}");
        workspace.label = format!("filler-{index}");
        workspace.number = index;
        projected.workspaces.push(workspace);
    }
    let mut state = ClientShellState::new(ClientShellConfig::from_config(&Config::default()));
    state.space_groups.create("SOC").expect("create group");
    state.space_groups.assign("ws_2", "SOC").expect("assign");
    state.space_groups.create("Later").expect("create group");
    for index in 4..=12 {
        state
            .space_groups
            .assign(&format!("ws_{index}"), "Later")
            .expect("assign filler");
    }
    state.set_snapshot(Box::new(projected));
    state.set_pane_surface(surface());
    state.compose(106, 14).expect("short grouped sidebar");
    state.workspace_scroll = usize::MAX;
    state.compose(106, 14).expect("scrolled to the bottom");
    assert!(
        workspace_hit(&state, "ws_2").is_none(),
        "member starts off screen"
    );

    state.reveal_workspace("ws_2");
    state.compose(106, 14).expect("revealed sidebar");

    let member = workspace_hit(&state, "ws_2").expect("member revealed").rect;
    assert_eq!(header_rect(&state, "SOC").y + 1, member.y);
}

#[test]
fn switch_workspace_follows_grouped_order() {
    let mut state = grouped_state(&[("SOC", &["ws_1"])]);
    state.compose(106, 24).expect("grouped sidebar");

    let mut first = ClientShellInput::default();
    state.record_binding(
        crate::input::KeybindMatch::Action(crate::input::KeybindAction::SwitchWorkspace(0)),
        &mut first,
    );
    assert_eq!(focus_target(&first), Some("ws_2"));

    let mut third = ClientShellInput::default();
    state.record_binding(
        crate::input::KeybindMatch::Action(crate::input::KeybindAction::SwitchWorkspace(2)),
        &mut third,
    );
    assert_eq!(focus_target(&third), Some("ws_1"));
}

#[test]
fn multi_endpoint_sidebar_ignores_space_groups() {
    let (mut state, _) = super::endpoints::state_with_remote();
    let mut projected = three_spaces();
    projected.revision = 2;
    state.set_snapshot(Box::new(projected));
    let mut replacement_surface = surface();
    replacement_surface.projection_revision = 2;
    state.set_pane_surface(replacement_surface);
    state.space_groups.create("SOC").expect("create group");
    state
        .space_groups
        .assign("ws_1", "SOC")
        .expect("assign workspace");
    state.compose(106, 28).expect("multi endpoint sidebar");

    assert!(state.hits.space_group_headers.is_empty());
    let mut first = ClientShellInput::default();
    state.record_binding(
        crate::input::KeybindMatch::Action(crate::input::KeybindAction::SwitchWorkspace(0)),
        &mut first,
    );
    assert_eq!(focus_target(&first), Some("ws_1"));
}

fn next_projection(state: &mut ClientShellState, edit: impl FnOnce(&mut ClientShellSnapshot)) {
    let mut projected = (**state.snapshot.as_ref().expect("current snapshot")).clone();
    projected.revision += 1;
    edit(&mut projected);
    let mut replacement_surface = surface();
    replacement_surface.projection_revision = projected.revision;
    state.set_snapshot(Box::new(projected));
    state.set_pane_surface(replacement_surface);
}

#[test]
fn new_workspace_joins_group_of_previously_focused_space() {
    let path = temp_preferences_path("inherit");
    let mut state = ClientShellState::new(
        ClientShellConfig::from_config(&Config::default()).with_preferences_path(path.clone()),
    );
    state.space_groups.create("SOC").expect("create group");
    state
        .space_groups
        .assign("ws_1", "SOC")
        .expect("assign workspace");
    state.set_snapshot(Box::new(three_spaces()));
    state.set_pane_surface(surface());

    next_projection(&mut state, |projected| {
        let mut created = projected.workspaces[0].clone();
        created.workspace_id = "ws_4".into();
        created.label = "delta".into();
        created.number = 4;
        projected.workspaces[0].focused = false;
        projected.focused_workspace_id = Some("ws_4".into());
        projected.workspaces.push(created);
    });

    assert_eq!(state.space_groups.group_of("ws_4"), Some("SOC"));
    let reloaded = ClientShellState::new(
        ClientShellConfig::from_config(&Config::default()).with_preferences_path(path.clone()),
    );
    assert_eq!(reloaded.space_groups.group_of("ws_4"), Some("SOC"));
    std::fs::remove_file(path).expect("remove space group preferences");
}

#[test]
fn automatic_reconcile_keeps_groups_saved_by_another_client() {
    let path = temp_preferences_path("two-clients");
    let attach = || {
        let mut state = ClientShellState::new(
            ClientShellConfig::from_config(&Config::default()).with_preferences_path(path.clone()),
        );
        state.set_snapshot(Box::new(three_spaces()));
        state.set_pane_surface(surface());
        state
    };
    let mut stale = attach();
    let mut other = attach();
    other.space_groups.create("Perso").expect("create group");
    other
        .space_groups
        .assign("ws_1", "Perso")
        .expect("assign workspace");
    other.persist_chrome_preferences(&mut ClientShellInput::default());

    next_projection(&mut stale, |projected| {
        let mut created = projected.workspaces[0].clone();
        created.workspace_id = "ws_4".into();
        created.focused = false;
        projected.workspaces.push(created);
    });

    assert_eq!(stale.space_groups.group_of("ws_4"), Some("Perso"));
    let reloaded = ClientShellState::new(
        ClientShellConfig::from_config(&Config::default()).with_preferences_path(path.clone()),
    );
    assert_eq!(reloaded.space_groups.group_of("ws_1"), Some("Perso"));
    assert_eq!(reloaded.space_groups.group_of("ws_4"), Some("Perso"));
    std::fs::remove_file(path).expect("remove space group preferences");
}

#[test]
fn closed_workspace_leaves_its_group() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);

    next_projection(&mut state, |projected| {
        projected
            .workspaces
            .retain(|workspace| workspace.workspace_id != "ws_2");
    });

    assert_eq!(state.space_groups.group_of("ws_2"), None);
    assert_eq!(state.space_groups.names(), ["SOC"]);
}

fn mouse_down(state: &mut ClientShellState, button: MouseButton, column: u16, row: u16) {
    state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Down(button),
        column,
        row,
        modifiers: KeyModifiers::empty(),
    })]);
}

fn header_rect(state: &ClientShellState, name: &str) -> Rect {
    state
        .hits
        .space_group_headers
        .iter()
        .find(|hit| hit.name == name)
        .unwrap_or_else(|| panic!("no header for {name:?}"))
        .rect
}

fn menu_labels(state: &ClientShellState) -> Vec<String> {
    match state.overlay.as_ref() {
        Some(ClientShellOverlay::ContextMenu(menu)) => menu
            .items()
            .iter()
            .map(|item| item.label.to_string())
            .collect(),
        other => panic!("expected a context menu, got {other:?}"),
    }
}

fn activate_menu_item(state: &mut ClientShellState, label: &str) {
    let index = menu_labels(state)
        .iter()
        .position(|candidate| candidate == label)
        .unwrap_or_else(|| panic!("menu has no {label:?}: {:?}", menu_labels(state)));
    state.activate_context_menu_item(index, &mut ClientShellInput::default());
}

fn open_header_menu(state: &mut ClientShellState, name: &str) {
    state.compose(106, 24).expect("grouped sidebar");
    let header = header_rect(state, name);
    mouse_down(state, MouseButton::Right, header.x + 2, header.y);
}

fn type_into_rename_overlay(state: &mut ClientShellState, text: &str) {
    match state.overlay.as_mut() {
        Some(ClientShellOverlay::Rename(rename)) => rename.input = TextEditor::new(text, false),
        other => panic!("expected a rename overlay, got {other:?}"),
    }
    state.save_rename_overlay(&mut ClientShellInput::default());
}

#[test]
fn clicking_group_header_toggles_collapse() {
    let mut state = grouped_state(&[("SOC", &["ws_2", "ws_3"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let header = header_rect(&state, "SOC");

    mouse_down(&mut state, MouseButton::Left, header.x + 2, header.y);

    assert!(state.space_groups.is_collapsed("SOC"));
    state.compose(106, 24).expect("collapsed sidebar");
    assert!(workspace_hit(&state, "ws_2").is_none());
}

#[test]
fn group_header_menu_lists_group_actions() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    open_header_menu(&mut state, "SOC");
    assert_eq!(
        menu_labels(&state),
        [
            "Rename group",
            "Collapse",
            "Move group up",
            "Move group down",
            "Delete group"
        ]
    );
}

#[test]
fn delete_group_menu_action_ungroups_members() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    open_header_menu(&mut state, "SOC");
    activate_menu_item(&mut state, "Delete group");
    assert!(state.space_groups.names().is_empty());
    assert_eq!(state.space_groups.group_of("ws_2"), None);
}

#[test]
fn move_group_menu_actions_reorder_groups() {
    let mut state = grouped_state(&[("SOC", &["ws_2"]), ("Perso", &["ws_3"])]);
    open_header_menu(&mut state, "Perso");
    activate_menu_item(&mut state, "Move group up");
    assert_eq!(state.space_groups.names(), ["Perso", "SOC"]);
}

#[test]
fn rename_group_overlay_renames_group() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    open_header_menu(&mut state, "SOC");
    activate_menu_item(&mut state, "Rename group");
    type_into_rename_overlay(&mut state, "Cyber");
    assert_eq!(state.space_groups.names(), ["Cyber"]);
    assert_eq!(state.space_groups.group_of("ws_2"), Some("Cyber"));
}

#[test]
fn renaming_group_to_existing_name_reports_error() {
    let mut state = grouped_state(&[("SOC", &["ws_2"]), ("Perso", &[])]);
    open_header_menu(&mut state, "SOC");
    activate_menu_item(&mut state, "Rename group");
    type_into_rename_overlay(&mut state, "Perso");
    assert_eq!(state.space_groups.names(), ["SOC", "Perso"]);
    assert_eq!(
        state.endpoint_error.as_deref(),
        Some("group \"Perso\" already exists")
    );
}

fn open_workspace_menu(state: &mut ClientShellState, workspace_id: &str) {
    state.compose(106, 24).expect("grouped sidebar");
    let rect = workspace_hit(state, workspace_id)
        .unwrap_or_else(|| panic!("no row for {workspace_id:?}"))
        .rect;
    mouse_down(state, MouseButton::Right, rect.x + 2, rect.y);
}

#[test]
fn workspace_menu_offers_move_to_group() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);

    open_workspace_menu(&mut state, "ws_1");
    let ungrouped = menu_labels(&state);
    assert_eq!(
        ungrouped.last().map(String::as_str),
        Some("Move to group...")
    );
    assert!(!ungrouped.iter().any(|label| label == "Remove from group"));

    state.overlay = None;
    open_workspace_menu(&mut state, "ws_2");
    let grouped = menu_labels(&state);
    assert!(grouped.ends_with(&[
        "Move to group...".to_string(),
        "Remove from group".to_string()
    ]));
}

#[test]
fn move_to_group_submenu_assigns_workspace() {
    let mut state = grouped_state(&[("SOC", &["ws_2"]), ("Perso", &[])]);
    open_workspace_menu(&mut state, "ws_1");
    activate_menu_item(&mut state, "Move to group...");
    assert_eq!(menu_labels(&state), ["SOC", "Perso", "+ New group..."]);

    activate_menu_item(&mut state, "Perso");

    assert_eq!(state.space_groups.group_of("ws_1"), Some("Perso"));
}

#[test]
fn new_group_overlay_creates_and_assigns() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    open_workspace_menu(&mut state, "ws_1");
    activate_menu_item(&mut state, "Move to group...");
    activate_menu_item(&mut state, "+ New group...");
    type_into_rename_overlay(&mut state, "  Perso ");

    assert_eq!(state.space_groups.names(), ["SOC", "Perso"]);
    assert_eq!(state.space_groups.group_of("ws_1"), Some("Perso"));
}

#[test]
fn new_group_with_existing_name_reuses_group() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    open_workspace_menu(&mut state, "ws_1");
    activate_menu_item(&mut state, "Move to group...");
    activate_menu_item(&mut state, "+ New group...");
    type_into_rename_overlay(&mut state, "SOC");

    assert_eq!(state.space_groups.names(), ["SOC"]);
    assert_eq!(state.space_groups.group_of("ws_1"), Some("SOC"));
}

#[test]
fn remove_from_group_menu_action_ungroups() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    open_workspace_menu(&mut state, "ws_2");
    activate_menu_item(&mut state, "Remove from group");
    assert_eq!(state.space_groups.group_of("ws_2"), None);
    assert_eq!(state.space_groups.names(), ["SOC"]);
}

fn drag_workspace(
    state: &mut ClientShellState,
    workspace_id: &str,
    via: (u16, u16),
    drop: (u16, u16),
) -> ClientShellInput {
    state.compose(106, 24).expect("grouped sidebar");
    let source = workspace_hit(state, workspace_id)
        .unwrap_or_else(|| panic!("no row for {workspace_id:?}"))
        .rect;
    mouse_down(state, MouseButton::Left, source.x + 2, source.y);
    for (column, row) in [via, drop] {
        state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::empty(),
        })]);
    }
    state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: drop.0,
        row: drop.1,
        modifiers: KeyModifiers::empty(),
    })])
}

fn moved_workspace(outcome: &ClientShellInput) -> Option<&str> {
    outcome.actions.iter().find_map(|action| match action {
        ClientShellAction::Endpoint { request, .. } => match &request.method {
            crate::api::schema::Method::WorkspaceMove(params) => Some(params.workspace_id.as_str()),
            _ => None,
        },
        _ => None,
    })
}

#[test]
fn dropping_workspace_on_group_header_assigns_it() {
    let mut state = grouped_state(&[("SOC", &["ws_3"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let beta = workspace_hit(&state, "ws_2").expect("beta row").rect;
    let header = header_rect(&state, "SOC");

    let release = drag_workspace(
        &mut state,
        "ws_1",
        (beta.x + 2, beta.y),
        (header.x + 2, header.y),
    );

    assert_eq!(state.space_groups.group_of("ws_1"), Some("SOC"));
    assert_eq!(moved_workspace(&release), Some("ws_1"));
}

#[test]
fn dropping_workspace_between_grouped_spaces_joins_group() {
    let mut state = grouped_state(&[("SOC", &["ws_2", "ws_3"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let beta = workspace_hit(&state, "ws_2").expect("beta row").rect;

    drag_workspace(
        &mut state,
        "ws_1",
        (beta.x + 2, beta.y),
        (beta.x + 2, beta.y),
    );

    assert_eq!(state.space_groups.group_of("ws_1"), Some("SOC"));
}

#[test]
fn dropping_workspace_in_ungrouped_area_removes_group() {
    let mut state = grouped_state(&[("SOC", &["ws_3"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let alpha = workspace_hit(&state, "ws_1").expect("alpha row").rect;
    let beta = workspace_hit(&state, "ws_2").expect("beta row").rect;

    drag_workspace(
        &mut state,
        "ws_3",
        (beta.x + 2, beta.y),
        (alpha.x + 2, alpha.y),
    );

    assert_eq!(state.space_groups.group_of("ws_3"), None);
}

fn move_insert_index(outcome: &ClientShellInput) -> Option<usize> {
    outcome.actions.iter().find_map(|action| match action {
        ClientShellAction::Endpoint { request, .. } => match &request.method {
            crate::api::schema::Method::WorkspaceMove(params) => Some(params.insert_index),
            _ => None,
        },
        _ => None,
    })
}

#[test]
fn dropping_below_last_group_keeps_that_group() {
    let mut state = grouped_state(&[("SOC", &["ws_1"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let beta = workspace_hit(&state, "ws_2").expect("beta row").rect;
    let alpha = workspace_hit(&state, "ws_1").expect("alpha row").rect;

    let release = drag_workspace(
        &mut state,
        "ws_3",
        (beta.x + 2, beta.y),
        (alpha.x + 2, alpha.bottom()),
    );

    assert_eq!(state.space_groups.group_of("ws_3"), Some("SOC"));
    // gamma is already last in server order, so no reorder is needed.
    assert_eq!(move_insert_index(&release), None);
    let frame = state.compose(106, 24).expect("regrouped sidebar");
    let rows = frame_rows(&frame);
    assert!(row_of(&rows, "▾ SOC") < row_of(&rows, "alpha"));
    assert!(row_of(&rows, "alpha") < row_of(&rows, "gamma"));
}

#[test]
fn dragging_last_member_by_one_row_keeps_its_group() {
    let mut state = grouped_state(&[("SOC", &["ws_1"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let alpha = workspace_hit(&state, "ws_1").expect("alpha row").rect;

    drag_workspace(
        &mut state,
        "ws_1",
        (alpha.x + 2, alpha.bottom()),
        (alpha.x + 2, alpha.bottom()),
    );

    assert_eq!(state.space_groups.group_of("ws_1"), Some("SOC"));
}

#[test]
fn dropping_at_end_of_ungrouped_section_ungroups_and_moves_last() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let gamma = workspace_hit(&state, "ws_3").expect("gamma row").rect;
    let blank_above_header = header_rect(&state, "SOC").y - 1;

    let release = drag_workspace(
        &mut state,
        "ws_2",
        (gamma.x + 2, gamma.y),
        (gamma.x + 2, blank_above_header),
    );

    assert_eq!(state.space_groups.group_of("ws_2"), None);
    assert_eq!(move_insert_index(&release), Some(3));
}

#[test]
fn drag_can_start_directly_over_a_group_header() {
    let mut state = grouped_state(&[("SOC", &["ws_3"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let header = header_rect(&state, "SOC");

    drag_workspace(
        &mut state,
        "ws_1",
        (header.x + 2, header.y),
        (header.x + 2, header.y),
    );

    assert_eq!(state.space_groups.group_of("ws_1"), Some("SOC"));
}

#[test]
fn drop_indicator_never_covers_a_group_header() {
    let mut state = grouped_state(&[("SOC", &["ws_2", "ws_3"])]);
    state.compose(106, 24).expect("grouped sidebar");
    let header = header_rect(&state, "SOC");
    let alpha = workspace_hit(&state, "ws_1").expect("alpha row").rect;
    mouse_down(&mut state, MouseButton::Left, alpha.x + 2, alpha.y);

    for row in alpha.y..header.y + 3 {
        state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: alpha.x + 2,
            row,
            modifiers: KeyModifiers::empty(),
        })]);
        if let Some(ClientChromeDrag::Workspace {
            target: Some((_, indicator)),
            ..
        }) = &state.chrome_drag
        {
            assert_ne!(*indicator, header.y, "drop line drawn over the header");
        }
    }
}

fn navigate_selection(state: &ClientShellState) -> Option<&str> {
    state
        .navigate_workspace_id
        .as_ref()
        .map(|target| target.workspace_id.as_str())
}

#[test]
fn navigate_mode_follows_grouped_order_and_skips_hidden_members() {
    let mut state = grouped_state(&[("SOC", &["ws_2"])]);
    state.compose(106, 24).expect("grouped sidebar");
    state.mode = ClientShellMode::Navigate;

    state.move_navigate_workspace(1);
    assert_eq!(navigate_selection(&state), Some("ws_1"));
    state.move_navigate_workspace(1);
    assert_eq!(navigate_selection(&state), Some("ws_3"));
    state.move_navigate_workspace(1);
    assert_eq!(navigate_selection(&state), Some("ws_2"));

    state.space_groups.toggle_collapsed("SOC");
    state.move_navigate_workspace(-1);
    assert_eq!(navigate_selection(&state), Some("ws_3"));
    state.move_navigate_workspace(1);
    assert_eq!(navigate_selection(&state), Some("ws_1"));
}

#[test]
fn space_groups_persist_across_client_restart() {
    let path = temp_preferences_path("persist");
    let config =
        ClientShellConfig::from_config(&Config::default()).with_preferences_path(path.clone());
    let mut state = ClientShellState::new(config);
    state.space_groups.create("SOC").expect("create group");
    state
        .space_groups
        .assign("ws_1", "SOC")
        .expect("assign workspace");
    state.space_groups.toggle_collapsed("SOC");
    state.persist_chrome_preferences(&mut ClientShellInput::default());

    let reloaded = ClientShellState::new(
        ClientShellConfig::from_config(&Config::default()).with_preferences_path(path.clone()),
    );
    assert_eq!(reloaded.space_groups, state.space_groups);
    assert!(reloaded.space_groups.is_collapsed("SOC"));
    std::fs::remove_file(path).expect("remove space group preferences");
}
