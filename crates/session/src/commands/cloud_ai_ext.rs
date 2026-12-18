//! 云端协作扩展与智能体模式 10 项引擎命令：
//! `cloud.sharedWithMe`、`cloud.team`、`cloud.moveFile`、`cloud.multiSheetUpload`、
//! `cloud.comments`、`cloud.syncStatus`、`ai.agent`、`ai.agent.discussion`、
//! `ai.agent.idea`、`ai.agent.depth`。

use serde_json::{Map, Value, json};

use super::cloud_ext::{cloud_files, load_cloud_state, save_cloud_state};
use super::fields::{Owner, array_field, set_array};
use super::share_ext::is_valid_email;
use super::{flag, index, required_topic, text};
use crate::cloud_store;
use crate::{Args, CommandError, Session};

pub(super) const AI_STATE_KEY: &str = "ai.state";

const AI_MOODS: &[&str] = &["neutral", "creative", "analytical", "playful", "focused"];
const AI_DEPTHS: &[&str] = &["fast", "deep"];

pub(super) fn load_ai_state(session: &Session) -> Map<String, Value> {
    session
        .preference(AI_STATE_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn save_ai_state(
    session: &mut Session,
    state: Map<String, Value>,
) -> Result<(), CommandError> {
    session.set_preference(AI_STATE_KEY, Value::Object(state))?;
    Ok(())
}

/// 当智能体处于讨论模式（`ai.agent.discussion` 开启）时，严格禁止一切 AI 写文档操作。
/// 执行层（`Session::run_internal`）对所有 AI 来源的写入命令统一调用此检查。
pub(crate) fn reject_if_discussion_mode(session: &Session) -> Result<(), CommandError> {
    let discussion = load_ai_state(session)
        .get("discussionMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if discussion {
        return Err(CommandError::BadArgs(
            "当前处于智能体讨论模式（仅对话），禁止修改导图内容".into(),
        ));
    }
    Ok(())
}

fn next_seq(state: &mut Map<String, Value>, key: &str) -> u64 {
    let cur = state.get(key).and_then(Value::as_u64).unwrap_or(0);
    let next = cur + 1;
    state.insert(key.into(), json!(next));
    next
}

/// 1. `cloud.sharedWithMe`：与我分享（list/add/accept/remove）。
pub(super) fn cloud_shared_with_me(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_cloud_state(session);
    let mut shared: Vec<Value> = state
        .get("sharedWithMe")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" => {
            let role_filter = text(args, "role");
            let items: Vec<Value> = shared
                .into_iter()
                .filter(|item| {
                    role_filter.is_none_or(|r| item.get("role").and_then(Value::as_str) == Some(r))
                })
                .collect();
            Ok(json!({
                "action": "list",
                "items": items,
                "count": items.len(),
            }))
        }
        "add" => {
            let title = text(args, "title")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("add 需要非空的 title 参数".into()))?;
            let owner = text(args, "owner")
                .map(str::trim)
                .filter(|s| is_valid_email(s))
                .ok_or_else(|| CommandError::BadArgs("owner 必须是有效邮箱".into()))?
                .to_lowercase();
            let role = text(args, "role").unwrap_or("viewer");
            if role != "editor" && role != "viewer" {
                return Err(CommandError::BadArgs(format!(
                    "role 仅支持 editor/viewer，收到 {role}"
                )));
            }
            let seq = next_seq(&mut state, "sharedSeq");
            let id = format!("shared-{seq}");
            let entry = json!({
                "id": id,
                "title": title,
                "owner": owner,
                "role": role,
                "accepted": false,
            });
            shared.push(entry.clone());
            state.insert("sharedWithMe".into(), json!(shared));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "add",
                "item": entry,
                "count": shared.len(),
            }))
        }
        "accept" => {
            let id = text(args, "id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("accept 需要 id 参数".into()))?;
            let mut found = false;
            for item in &mut shared {
                if item.get("id").and_then(Value::as_str) == Some(id) {
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert("accepted".into(), json!(true));
                    }
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(CommandError::BadArgs(format!("未找到分享项 {id}")));
            }
            state.insert("sharedWithMe".into(), json!(shared));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "accept",
                "id": id,
                "accepted": true,
            }))
        }
        "remove" => {
            let id = text(args, "id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("remove 需要 id 参数".into()))?;
            let before = shared.len();
            shared.retain(|item| item.get("id").and_then(Value::as_str) != Some(id));
            if shared.len() == before {
                return Err(CommandError::BadArgs(format!("未找到分享项 {id}")));
            }
            state.insert("sharedWithMe".into(), json!(shared));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "remove",
                "id": id,
                "removed": true,
                "count": shared.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/add/accept/remove，收到 {other}"
        ))),
    }
}

/// 2. `cloud.team`：团队与空间（list/createTeam/createSpace/inviteMember）。
pub(super) fn cloud_team(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_cloud_state(session);
    let mut teams: Vec<Value> = state
        .get("teams")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" => Ok(json!({
            "action": "list",
            "teams": teams,
            "count": teams.len(),
        })),
        "createTeam" => {
            let name = text(args, "name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("createTeam 需要非空的 name 参数".into()))?;
            let seq = next_seq(&mut state, "teamSeq");
            let id = format!("team-{seq}");
            let team = json!({
                "id": id,
                "name": name,
                "spaces": ["默认空间"],
                "members": [],
            });
            teams.push(team.clone());
            state.insert("teams".into(), json!(teams));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "createTeam",
                "team": team,
                "count": teams.len(),
            }))
        }
        "createSpace" => {
            let team_id = text(args, "teamId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("createSpace 需要 teamId 参数".into()))?;
            let space = text(args, "space")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("createSpace 需要非空的 space 参数".into()))?;
            let mut updated_spaces = None;
            for team in &mut teams {
                if team.get("id").and_then(Value::as_str) == Some(team_id) {
                    let mut spaces: Vec<String> = team
                        .get("spaces")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    if !spaces.iter().any(|s| s == space) {
                        spaces.push(space.to_string());
                    }
                    if let Some(obj) = team.as_object_mut() {
                        obj.insert("spaces".into(), json!(spaces));
                    }
                    updated_spaces = Some(spaces);
                    break;
                }
            }
            let spaces = updated_spaces
                .ok_or_else(|| CommandError::BadArgs(format!("未找到团队 {team_id}")))?;
            state.insert("teams".into(), json!(teams));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "createSpace",
                "teamId": team_id,
                "space": space,
                "spaces": spaces,
            }))
        }
        "inviteMember" => {
            let team_id = text(args, "teamId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("inviteMember 需要 teamId 参数".into()))?;
            let email = text(args, "email")
                .map(str::trim)
                .filter(|s| is_valid_email(s))
                .ok_or_else(|| CommandError::BadArgs("email 必须是有效邮箱".into()))?
                .to_lowercase();
            let role = text(args, "role").unwrap_or("member");
            if !["admin", "member", "guest"].contains(&role) {
                return Err(CommandError::BadArgs(format!(
                    "role 仅支持 admin/member/guest，收到 {role}"
                )));
            }
            let mut member_count = None;
            for team in &mut teams {
                if team.get("id").and_then(Value::as_str) == Some(team_id) {
                    let mut members: Vec<Value> = team
                        .get("members")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let mut exists = false;
                    for m in &mut members {
                        if m.get("email").and_then(Value::as_str) == Some(email.as_str()) {
                            if let Some(obj) = m.as_object_mut() {
                                obj.insert("role".into(), json!(role));
                            }
                            exists = true;
                            break;
                        }
                    }
                    if !exists {
                        members.push(json!({"email": email, "role": role}));
                    }
                    member_count = Some(members.len());
                    if let Some(obj) = team.as_object_mut() {
                        obj.insert("members".into(), json!(members));
                    }
                    break;
                }
            }
            let count = member_count
                .ok_or_else(|| CommandError::BadArgs(format!("未找到团队 {team_id}")))?;
            state.insert("teams".into(), json!(teams));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "inviteMember",
                "teamId": team_id,
                "email": email,
                "role": role,
                "memberCount": count,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/createTeam/createSpace/inviteMember，收到 {other}"
        ))),
    }
}

/// 3. `cloud.moveFile`：移动或重命名云端文件与文件夹。
pub(super) fn cloud_move_file(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_cloud_state(session);
    if let Some(old_folder) = text(args, "fromFolder")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let new_folder = text(args, "toFolder")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs("重命名文件夹需要 toFolder 参数".into()))?;
        let mut folders: Vec<String> = state
            .get("folders")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut moved_files = 0usize;
        let mut files = cloud_files(&state);
        for f in &mut files {
            if f.get("folder").and_then(Value::as_str) == Some(old_folder) {
                if let Some(obj) = f.as_object_mut() {
                    obj.insert("folder".into(), json!(new_folder));
                }
                moved_files += 1;
            }
        }
        let mut folder_found = false;
        for fld in &mut folders {
            if fld == old_folder {
                *fld = new_folder.to_string();
                folder_found = true;
            }
        }
        if !folder_found && moved_files == 0 {
            return Err(CommandError::BadArgs(format!("未找到文件夹 {old_folder}")));
        }
        state.insert("folders".into(), json!(folders));
        state.insert("files".into(), json!(files));
        save_cloud_state(session, state)?;
        return Ok(json!({
            "kind": "folder",
            "fromFolder": old_folder,
            "toFolder": new_folder,
            "movedFiles": moved_files,
        }));
    }

    let file_id = text(args, "fileId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("需要 fileId 或 fromFolder 参数".into()))?;
    let new_title = text(args, "title").map(str::trim).filter(|s| !s.is_empty());
    let new_folder = text(args, "folder")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if new_title.is_none() && new_folder.is_none() {
        return Err(CommandError::BadArgs(
            "至少需要指定 title 或 folder 之一".into(),
        ));
    }

    let mut files = cloud_files(&state);
    let mut updated = None;
    for f in &mut files {
        if f.get("id").and_then(Value::as_str) == Some(file_id) {
            if let Some(obj) = f.as_object_mut() {
                if let Some(t) = new_title {
                    obj.insert("title".into(), json!(t));
                }
                if let Some(fld) = new_folder {
                    obj.insert("folder".into(), json!(fld));
                }
            }
            updated = Some(f.clone());
            break;
        }
    }
    let record =
        updated.ok_or_else(|| CommandError::BadArgs(format!("未找到云端文件 {file_id}")))?;
    state.insert("files".into(), json!(files));
    save_cloud_state(session, state)?;
    Ok(json!({
        "kind": "file",
        "fileId": file_id,
        "title": record["title"],
        "folder": record["folder"],
    }))
}

/// 4. `cloud.multiSheetUpload`：上传多画布导图（支持超过 3 张画布的整包或真实拆分打包上传与读回校验）。
pub(super) fn cloud_multi_sheet_upload(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_count = session.doc().sheets().len();
    let mode = text(args, "mode").unwrap_or("split");
    if mode != "split" && mode != "combined" {
        return Err(CommandError::BadArgs(format!(
            "mode 仅支持 split/combined，收到 {mode}"
        )));
    }
    let chunk_size = index(args, "chunkSize").unwrap_or(3).clamp(1, 20);
    let space = text(args, "space").unwrap_or("myWorks");
    if space != "myWorks" && space != "team" {
        return Err(CommandError::BadArgs(format!(
            "space 仅支持 myWorks/team，收到 {space}"
        )));
    }

    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = cloud_store::load_index(&root)?;
    let mut files = cloud_files(&state);
    let mut uploaded_ids = Vec::new();
    let mut uploads = Vec::new();
    let base_title = text(args, "title")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("多画布导图");

    let chunks = if mode == "split" && sheet_count > chunk_size {
        sheet_count.div_ceil(chunk_size)
    } else {
        1
    };

    for idx in 0..chunks {
        let seq = next_seq(&mut state, "fileSeq");
        let rev = next_seq(&mut state, "revision");
        let id = format!("cloud-{seq}");
        let start = idx * chunk_size;
        let end = if chunks == 1 {
            sheet_count
        } else {
            ((idx + 1) * chunk_size).min(sheet_count)
        };
        let sheet_indices: Vec<usize> = (start..end).collect();
        let count_in_chunk = sheet_indices.len();
        let title = if chunks == 1 {
            base_title.to_string()
        } else {
            format!("{base_title} ({}/{})", idx + 1, chunks)
        };

        let (pkg_bytes, topic_count) = if chunks == 1 {
            (
                cloud_store::serialize_session_package(session)?,
                session.doc().live_count(),
            )
        } else {
            cloud_store::extract_sheets_package(session, &sheet_indices)?
        };
        let (sha, blob_path) = cloud_store::put_blob_verified(&root, &pkg_bytes)?;
        let readback = cloud_store::get_blob_verified(&root, &sha)?;
        if let Some((pw, _)) = session.active_encryption() {
            let parsed = Session::from_bytes_with_password(readback, &pw)?;
            if parsed.doc().sheets().len() != count_in_chunk {
                return Err(CommandError::Io("多画布拆包读回校验画布数不一致".into()));
            }
        } else if session.is_readable() {
            let parsed = Session::from_bytes(readback)?;
            if parsed.doc().sheets().len() != count_in_chunk {
                return Err(CommandError::Io("多画布拆包读回校验画布数不一致".into()));
            }
        }

        if let Some(ep) = cloud_store::configured_endpoint(session) {
            let token_env = cloud_store::configured_token_env(session);
            let _ = cloud_store::upload_to_http_endpoint(
                &ep,
                token_env.as_deref(),
                &cloud_store::HttpUpload {
                    file_id: &id,
                    title: &title,
                    space,
                    folder: "/",
                    bytes: &pkg_bytes,
                    expected_sha: &sha,
                },
            )?;
        }

        files.push(json!({
            "id": id,
            "title": title,
            "space": space,
            "folder": "/",
            "sheetCount": count_in_chunk,
            "topicCount": topic_count,
            "byteSize": pkg_bytes.len(),
            "sha256": sha,
            "blobPath": blob_path.display().to_string(),
            "starred": false,
            "trashed": false,
            "revision": rev,
            "source": "multiSheetUpload",
            "synced": true,
            "updatedAtMs": cloud_store::now_ms(),
        }));
        uploads.push(json!({
            "fileId": id,
            "title": title,
            "sheetCount": count_in_chunk,
            "topicCount": topic_count,
            "byteSize": pkg_bytes.len(),
            "sha256": sha,
            "verified": true,
        }));
        uploaded_ids.push(id);
    }

    state.insert("files".into(), json!(files));
    save_cloud_state(session, state)?;

    Ok(json!({
        "mode": mode,
        "sheetCount": sheet_count,
        "exceedsThree": sheet_count > 3,
        "chunkSize": chunk_size,
        "uploadedFileIds": uploaded_ids,
        "uploadedCount": uploaded_ids.len(),
        "uploads": uploads,
        "verified": true,
        "storeDir": root.display().to_string(),
    }))
}

/// 5. `cloud.comments`：主题评论（add/edit/delete/list，写入 `topic.extra["comments"]`，支持撤销/重做与只读拒绝）。
pub(super) fn cloud_comments(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let topic_key = required_topic(session, args, "topic")?;
    let action = text(args, "action").unwrap_or("list");
    let mut comments = array_field(session, Owner::Topic(topic_key), "comments")?;

    match action {
        "list" => Ok(json!({
            "action": "list",
            "comments": comments,
            "count": comments.len(),
        })),
        "add" => {
            let content = text(args, "content")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("add 需要非空的 content 参数".into()))?;
            let author = text(args, "author").unwrap_or("当前用户");
            let id = format!("cmt-{}", session.fresh_id());
            let entry = json!({
                "id": id,
                "author": author,
                "content": content,
                "edited": false,
            });
            comments.push(entry.clone());
            set_array(
                session,
                Owner::Topic(topic_key),
                "comments",
                comments.clone(),
            )?;
            Ok(json!({
                "action": "add",
                "comment": entry,
                "count": comments.len(),
            }))
        }
        "edit" => {
            let id = text(args, "commentId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("edit 需要 commentId 参数".into()))?;
            let content = text(args, "content")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("edit 需要非空的 content 参数".into()))?;
            let mut found = false;
            for c in &mut comments {
                if c.get("id").and_then(Value::as_str) == Some(id) {
                    if let Some(obj) = c.as_object_mut() {
                        obj.insert("content".into(), json!(content));
                        obj.insert("edited".into(), json!(true));
                    }
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(CommandError::BadArgs(format!("未找到评论 {id}")));
            }
            set_array(
                session,
                Owner::Topic(topic_key),
                "comments",
                comments.clone(),
            )?;
            Ok(json!({
                "action": "edit",
                "commentId": id,
                "content": content,
                "count": comments.len(),
            }))
        }
        "delete" => {
            let id = text(args, "commentId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("delete 需要 commentId 参数".into()))?;
            let before = comments.len();
            comments.retain(|c| c.get("id").and_then(Value::as_str) != Some(id));
            if comments.len() == before {
                return Err(CommandError::BadArgs(format!("未找到评论 {id}")));
            }
            set_array(
                session,
                Owner::Topic(topic_key),
                "comments",
                comments.clone(),
            )?;
            Ok(json!({
                "action": "delete",
                "commentId": id,
                "count": comments.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/add/edit/delete，收到 {other}"
        ))),
    }
}

/// 6. `cloud.syncStatus`：真实连接状态查询、后端配置、离线切换、重新连接与待同步队列冲刷。
pub(super) fn cloud_sync_status(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("status");
    if action == "configure" {
        cloud_store::set_http_endpoint(session, text(args, "endpoint"), text(args, "tokenEnv"))?;
    }
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = cloud_store::load_index(&root)?;
    let endpoint = cloud_store::configured_endpoint(session);
    let token_env = cloud_store::configured_token_env(session);
    let cur_status = state
        .get("syncStatus")
        .and_then(Value::as_str)
        .unwrap_or("connected")
        .to_string();

    let mut flushed_count = 0usize;
    let (status, notice) = match action {
        "configure" => {
            if let Some(ref ep) = endpoint {
                cloud_store::probe_http_endpoint(ep, token_env.as_deref())?;
                (
                    "connected".to_string(),
                    "已配置并验证自托管云端 HTTP 服务连通",
                )
            } else {
                ("connected".to_string(), "已配置持久化云端存储目录")
            }
        }
        "status" => {
            let pending_q = cloud_store::index_pending_queue(&state).len();
            if cur_status == "offline" {
                (
                    cur_status,
                    "当前处于离线模式，修改已写入本地待同步队列并在重连后自动冲刷",
                )
            } else if let Some(ref ep) = endpoint {
                match cloud_store::probe_http_endpoint(ep, token_env.as_deref()) {
                    Ok(_) => (
                        "connected".to_string(),
                        if pending_q > 0 {
                            "云端服务在线，存在待冲刷的离线同步项"
                        } else {
                            "云端连接正常"
                        },
                    ),
                    Err(_) => (
                        "disconnected".to_string(),
                        "无法连接已配置的自托管云端服务，请检查网络或服务状态",
                    ),
                }
            } else {
                ("connected".to_string(), "云端持久化存储正常")
            }
        }
        "offline" => (
            "offline".to_string(),
            "已切换为离线模式，待同步内容将暂存本地队列",
        ),
        "reconnect" | "sync" => {
            if let Some(ref ep) = endpoint {
                cloud_store::probe_http_endpoint(ep, token_env.as_deref())?;
            }
            flushed_count = cloud_store::flush_pending_queue(
                &root,
                &mut state,
                endpoint.as_deref(),
                token_env.as_deref(),
            )?;
            (
                "connected".to_string(),
                if flushed_count > 0 {
                    "已重新连接并完成离线队列同步校验"
                } else {
                    "已重新连接到云端"
                },
            )
        }
        other => {
            return Err(CommandError::BadArgs(format!(
                "action 仅支持 status/offline/reconnect/sync/configure，收到 {other}"
            )));
        }
    };

    let pending_queue_count = cloud_store::index_pending_queue(&state).len();
    let pending_changes = usize::from(session.is_dirty()) + pending_queue_count;
    state.insert("syncStatus".into(), json!(status));
    save_cloud_state(session, state)?;

    Ok(json!({
        "status": status,
        "online": status == "connected",
        "backend": if endpoint.is_some() { "http" } else { "directory" },
        "storeDir": root.display().to_string(),
        "endpoint": endpoint,
        "pendingChanges": pending_changes,
        "pendingQueueCount": pending_queue_count,
        "flushedCount": flushed_count,
        "notice": notice,
    }))
}

/// 7. `ai.agent`：智能体对话面板——真实模型流式对话 + 受控命令提案（提案-确认-执行管线）。
///
/// 行为契约：
/// - 未配置 provider 明确报错，绝不模板拼接冒充回答；
/// - 回复真实走流式管线（SSE/ndjson），逐块证据随结果返回；
/// - 心情/灵感模式/推理深度/导图上下文/附件内容真实进入请求体；
/// - 模型可返回 `{"reply":..., "proposals":[{command,args}]}`；写操作默认不执行，
///   经 `action=confirmProposals` 确认或 `autoConfirm: true` 后才走命令事务落笔，可撤销；
/// - 讨论模式下执行层硬拒绝一切提案写入；危险命令（file./cloud./account./tools./app./edit.undo 等）
///   与未知命令在确认前校验即拒绝。
pub(super) fn ai_agent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let cur_open = state
        .get("agentOpen")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let open = flag(args, "enabled").unwrap_or(if text(args, "prompt").is_some() {
        true
    } else {
        !cur_open
    });
    let discussion_only = state
        .get("discussionMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let depth = state
        .get("depth")
        .and_then(Value::as_str)
        .unwrap_or("fast")
        .to_string();

    // 确认并执行提案：与对话分开的显式确认步骤
    if text(args, "action") == Some("confirmProposals") {
        if discussion_only {
            return Err(CommandError::BadArgs(
                "当前处于智能体讨论模式（仅对话），执行层拒绝一切提案写入".into(),
            ));
        }
        let proposals = args
            .get("proposals")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| {
                CommandError::BadArgs("confirmProposals 需要 proposals 数组参数".into())
            })?;
        let summary = super::ai_ops_ext::execute_proposals(session, &proposals)?;
        state.insert("agentOpen".into(), json!(open));
        save_ai_state(session, state)?;
        return Ok(json!({
            "open": open,
            "action": "confirmProposals",
            "executed": true,
            "executedCount": summary.0,
            "results": summary.1,
        }));
    }

    let mut reply: Option<String> = None;
    let mut model_used = false;
    let mut provider_meta: Option<Value> = None;
    let mut streamed = false;
    let mut stream_events: Vec<String> = Vec::new();
    let mut depth_report = json!({ "requested": depth });
    let mut proposals_json = json!([]);
    let mut executed = false;
    let mut executed_count = 0usize;
    let mut rejected_writes = 0usize;
    let mut exec_results: Vec<Value> = Vec::new();
    let mut session_id: Option<String> = None;

    if let Some(prompt) = text(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let cfg = crate::ai_provider::require_provider(session)?;

        // 会话上下文：按文件隔离的真实持久化会话
        let file_key = super::ai_ops_ext::chat_file_key(session);
        let store_dir = crate::cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
        let mut index = super::ai_ops_ext::load_session_index(&store_dir, &file_key)?;
        let active = text(args, "sessionId")
            .map(str::to_string)
            .or_else(|| {
                index
                    .get("activeSessionId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| {
                index
                    .get("sessions")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.last())
                    .and_then(|s| s.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        let active_id = match active {
            Some(id) => id,
            None => {
                // 首次对话自动创建会话（真实落盘）
                let seq = index.get("seq").and_then(Value::as_u64).unwrap_or(0) + 1;
                index.insert("seq".into(), json!(seq));
                let id = format!("ai-sess-{seq}");
                let mut arr = index
                    .get("sessions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                arr.push(json!({ "id": id, "title": format!("会话 {seq}") }));
                index.insert("sessions".into(), json!(arr));
                index.insert("activeSessionId".into(), json!(id));
                id
            }
        };
        session_id = Some(active_id.clone());
        let mut messages =
            super::ai_ops_ext::load_session_messages(&store_dir, &file_key, &active_id)?;

        // 系统提示：模式/心情/深度/导图真实大纲（含主题 ID，供提案引用）
        let idea_on = state
            .get("ideaMode")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mood = state
            .get("ideaMood")
            .and_then(Value::as_str)
            .unwrap_or("creative");
        let outline = super::ai_ops_ext::outline_with_ids(session, 24);
        let sys = format!(
            "你是思维导图助{}。当前模式：{}，推理深度：{}。{}{}当前导图共 {} 个主题。\n导图大纲（含主题 ID，供命令提案引用）：\n{}\n\
            当你希望修改导图时，回复必须是 JSON：{{\"reply\":\"给用户的中文说明\",\"proposals\":[{{\"command\":\"命令ID\",\"args\":{{...}}}}]}}；\
            只使用 mindmap 命令（topic./insert./sheet./style./text./structure./doc. 前缀），禁止 file./cloud./account./tools./edit.undo。\
            不需要修改导图时直接回复中文说明即可。",
            if idea_on {
                "手（灵感模式）"
            } else {
                "手"
            },
            if discussion_only {
                "仅讨论（只读，绝不修改导图）"
            } else {
                "读写协作"
            },
            depth,
            if idea_on {
                format!("灵感模式已开启，心情：{mood}。")
            } else {
                String::new()
            },
            if discussion_only {
                "讨论模式下你提出的任何写入都不会被执行。"
            } else {
                ""
            },
            session.doc().live_count(),
            outline,
        );

        // 附件真实内容按模型能力装载
        let attachments = super::ai_ops_ext::load_attachments_for_chat(session)?;

        // 组装消息历史（最近 20 条）+ 本次输入
        let mut chat_msgs: Vec<crate::ai_provider::ChatMessage> = messages
            .iter()
            .rev()
            .take(20)
            .rev()
            .filter_map(|m| {
                Some(crate::ai_provider::ChatMessage {
                    role: m.get("role")?.as_str()?.to_string(),
                    content: m.get("content")?.as_str()?.to_string(),
                })
            })
            .collect();
        chat_msgs.push(crate::ai_provider::ChatMessage {
            role: "user".into(),
            content: prompt.to_string(),
        });

        let outcome = crate::ai_provider::chat(
            &cfg,
            &crate::ai_provider::ChatRequest {
                task: "agent.chat",
                system: &sys,
                messages: &chat_msgs,
                attachments: &attachments,
                depth: &depth,
            },
        )?;
        model_used = true;
        streamed = outcome.streamed;
        stream_events = outcome.stream_events.clone();
        depth_report = json!({
            "requested": depth,
            "applied": outcome.depth_applied,
            "note": outcome.depth_note,
        });
        provider_meta = Some(json!({
            "protocol": outcome.meta.protocol,
            "model": outcome.meta.model,
            "target": outcome.meta.endpoint_or_cmd,
            "usage": outcome.meta.usage,
        }));

        // 解析结构化提案；非 JSON 回复整体作为纯文本回答
        let mut answer = outcome.text.clone();
        let mut proposals: Vec<Value> = Vec::new();
        let trimmed = outcome.text.trim();
        let unwrapped = trimmed
            .strip_prefix("```json")
            .or_else(|| trimmed.strip_prefix("```"))
            .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
            .unwrap_or(trimmed);
        if let Ok(v) = serde_json::from_str::<Value>(unwrapped)
            && v.is_object()
        {
            if let Some(r) = v.get("reply").and_then(Value::as_str) {
                answer = r.to_string();
            }
            if let Some(arr) = v.get("proposals").and_then(Value::as_array) {
                proposals = arr.clone();
            }
        }
        proposals_json = json!(proposals);

        // 持久化真实消息（按文件/会话隔离）
        messages.push(json!({ "role": "user", "content": prompt }));
        messages.push(json!({ "role": "assistant", "content": answer }));
        super::ai_ops_ext::save_session_messages(&store_dir, &file_key, &active_id, &messages)?;
        index.insert("activeSessionId".into(), json!(active_id.clone()));
        super::ai_ops_ext::save_session_index(&store_dir, &file_key, &index)?;

        // 记录真实思考/工具轨迹（供 ai.thinking 展示与复制）
        super::ai_ops_ext::record_trace(
            session,
            "agent.chat",
            &json!({
                "model": provider_meta.as_ref().and_then(|p| p.get("model").cloned()),
                "streamed": streamed,
                "streamChunks": stream_events.len(),
                "usage": provider_meta.as_ref().and_then(|p| p.get("usage").cloned()),
                "proposalCount": proposals.len(),
            }),
        );

        // autoConfirm：立即走命令事务执行（讨论模式下全部记为执行层拒绝）
        if flag(args, "autoConfirm") == Some(true) && !proposals.is_empty() {
            if discussion_only {
                rejected_writes = proposals.len();
            } else {
                let summary = super::ai_ops_ext::execute_proposals(session, &proposals)?;
                executed = true;
                executed_count = summary.0;
                exec_results = summary.1;
            }
        }
        reply = Some(answer);
    }

    state.insert("agentOpen".into(), json!(open));
    save_ai_state(session, state)?;

    Ok(json!({
        "open": open,
        "discussionOnly": discussion_only,
        "depth": depth_report,
        "modelUsed": model_used,
        "provider": provider_meta,
        "reply": reply,
        "streamed": streamed,
        "streamChunks": stream_events.len(),
        "streamEvents": stream_events,
        "proposals": proposals_json,
        "executed": executed,
        "executedCount": executed_count,
        "rejectedWrites": rejected_writes,
        "results": exec_results,
        "sessionId": session_id,
    }))
}

/// 8. `ai.agent.discussion`：智能体讨论模式（只对话不修改导图内容）。
pub(super) fn ai_agent_discussion(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let cur = state
        .get("discussionMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    state.insert("discussionMode".into(), json!(enabled));
    save_ai_state(session, state)?;
    Ok(json!({
        "discussionMode": enabled,
        "canMutateMap": !enabled,
    }))
}

/// 9. `ai.agent.idea`：智能体灵感模式与心情选择。
pub(super) fn ai_agent_idea(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let cur_enabled = state
        .get("ideaMode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(if text(args, "mood").is_some() {
        true
    } else {
        !cur_enabled
    });
    let mood = match text(args, "mood") {
        Some(m) => {
            if !AI_MOODS.contains(&m) {
                return Err(CommandError::BadArgs(format!(
                    "mood 仅支持 {}，收到 {m}",
                    AI_MOODS.join("/")
                )));
            }
            m.to_string()
        }
        None => state
            .get("ideaMood")
            .and_then(Value::as_str)
            .unwrap_or("creative")
            .to_string(),
    };

    state.insert("ideaMode".into(), json!(enabled));
    state.insert("ideaMood".into(), json!(mood));
    save_ai_state(session, state)?;

    Ok(json!({
        "enabled": enabled,
        "mood": mood,
    }))
}

/// 10. `ai.agent.depth`：智能体快速/深度模式切换。
pub(super) fn ai_agent_depth(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let mode = match text(args, "mode") {
        Some(m) => {
            if !AI_DEPTHS.contains(&m) {
                return Err(CommandError::BadArgs(format!(
                    "mode 仅支持 {}，收到 {m}",
                    AI_DEPTHS.join("/")
                )));
            }
            m
        }
        None => {
            let cur = state.get("depth").and_then(Value::as_str).unwrap_or("fast");
            if cur == "fast" { "deep" } else { "fast" }
        }
    };
    state.insert("depth".into(), json!(mode));
    save_ai_state(session, state)?;
    Ok(json!({
        "mode": mode,
    }))
}
