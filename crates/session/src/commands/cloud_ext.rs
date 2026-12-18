//! 分享协作深化与云端文件管理 10 项引擎命令：
//! `share.invite`、`share.manageAccess`、`share.realtime`、`share.followView`、
//! `share.report`、`cloud.saveToCloud`、`cloud.uploadLocal`、`cloud.myWorks`、
//! `cloud.starred`、`cloud.trash`。
//!
//! 协作状态复用 `share.state`，云端工作区状态持久化在偏好键 `cloud.state` 下。

use serde_json::{Map, Value, json};

use super::share_ext::{is_valid_email, load_share_state, save_share_state};
use super::{flag, index, text};
use crate::{Args, CommandError, Session, cloud_store, collab_store, store};
use mm_format_xmind::sha256_hex;
use std::path::Path;

pub(super) const CLOUD_STATE_KEY: &str = "cloud.state";

const COLLAB_ROLES: &[&str] = &["editor", "viewer"];
const ACCESS_ROLES: &[&str] = &["owner", "editor", "viewer"];
const REPORT_REASONS: &[&str] = &["spam", "copyright", "abuse", "inappropriate", "other"];
const CLOUD_SPACES: &[&str] = &["myWorks", "team"];

pub(super) fn load_cloud_state(session: &Session) -> Map<String, Value> {
    if let Some(root) = cloud_store::peek_store_dir(session)
        && let Ok(idx) = cloud_store::load_index(&root)
    {
        return idx;
    }
    session
        .preference(CLOUD_STATE_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn save_cloud_state(
    session: &mut Session,
    state: Map<String, Value>,
) -> Result<(), CommandError> {
    let root = cloud_store::resolve_store_dir(session, None)?;
    cloud_store::save_index(&root, &state)?;
    // 偏好中仅同步轻量状态摘要，避免大文件列表撑爆 64KB 偏好上限
    let sync_status = state
        .get("syncStatus")
        .and_then(Value::as_str)
        .unwrap_or("connected");
    let last_id = state
        .get("lastSyncedFileId")
        .cloned()
        .unwrap_or(Value::Null);
    session.set_preference(
        CLOUD_STATE_KEY,
        json!({
            "syncStatus": sync_status,
            "lastSyncedFileId": last_id,
            "storeDir": root.display().to_string(),
        }),
    )?;
    Ok(())
}

pub(super) fn cloud_files(state: &Map<String, Value>) -> Vec<Value> {
    state
        .get("files")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn next_counter(state: &mut Map<String, Value>, key: &str) -> u64 {
    let cur = state.get(key).and_then(Value::as_u64).unwrap_or(0);
    let next = cur + 1;
    state.insert(key.into(), json!(next));
    next
}

fn doc_topic_count(session: &Session) -> usize {
    session.doc().live_count()
}

fn default_doc_title(session: &Session) -> String {
    session
        .doc()
        .sheets()
        .first()
        .and_then(|s| s.title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名导图")
        .to_string()
}

fn resolve_share_cloud_id(session: &Session, state: &Map<String, Value>, args: &Args) -> String {
    if let Some(id) = text(args, "cloudId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return id.to_string();
    }
    if let Some(id) = state.get("cloudId").and_then(Value::as_str) {
        return id.to_string();
    }
    let sheet_id = session
        .doc()
        .sheets()
        .first()
        .map(|s| s.id.as_str())
        .unwrap_or("sheet");
    let clean: String = sheet_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    format!(
        "cloud-{}",
        if clean.is_empty() { "mindmap" } else { &clean }
    )
}

/// 1. `share.invite`：持久化邀请协作者，并支持接收方跨会话 `list`/`accept`/`decline` 确认。
pub(super) fn share_invite(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("send");
    let email = text(args, "email")
        .map(str::trim)
        .filter(|s| is_valid_email(s))
        .ok_or_else(|| CommandError::BadArgs("email 必须是有效的邮箱地址".into()))?
        .to_lowercase();
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;

    if action == "list" {
        let invites = collab_store::list_invites_for_email(&root, &email)?;
        return Ok(json!({
            "action": "list",
            "email": email,
            "invites": invites,
            "count": invites.len(),
            "storeDir": root.display().to_string(),
        }));
    }

    let mut state = load_share_state(session);
    let cloud_id = resolve_share_cloud_id(session, &state, args);

    if action == "accept" || action == "decline" {
        let mut room = collab_store::load_room(&root, &cloud_id)?
            .ok_or_else(|| CommandError::BadArgs(format!("未找到协作会话 {cloud_id}")))?;
        let mut collaborators: Vec<Value> = room
            .get("collaborators")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let next_status = if action == "accept" {
            "accepted"
        } else {
            "declined"
        };
        let mut matched_role = None;
        for entry in &mut collaborators {
            if entry.get("email").and_then(Value::as_str) == Some(email.as_str()) {
                if let Some(obj) = entry.as_object_mut() {
                    obj.insert("status".into(), json!(next_status));
                    obj.insert("respondedAtMs".into(), json!(cloud_store::now_ms()));
                    matched_role = obj.get("role").and_then(Value::as_str).map(str::to_string);
                }
                break;
            }
        }
        let role = matched_role.ok_or_else(|| {
            CommandError::BadArgs(format!("在协作会话 {cloud_id} 中未找到给 {email} 的邀请"))
        })?;
        room.insert("collaborators".into(), json!(collaborators));
        collab_store::save_room(&root, &cloud_id, room)?;

        state.insert("cloudId".into(), json!(cloud_id));
        state.insert("collaborators".into(), json!(collaborators));
        save_share_state(session, state)?;
        return Ok(json!({
            "action": action,
            "cloudId": cloud_id,
            "email": email,
            "role": role,
            "status": next_status,
            "persisted": true,
            "storeDir": root.display().to_string(),
        }));
    }

    if action != "send" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 send/list/accept/decline，收到 {action}"
        )));
    }

    let role = text(args, "role").unwrap_or("viewer");
    if !COLLAB_ROLES.contains(&role) {
        return Err(CommandError::BadArgs(format!(
            "role 仅支持 {}，收到 {role}",
            COLLAB_ROLES.join("/")
        )));
    }
    let message = text(args, "message").unwrap_or("");

    let mut room = collab_store::load_room(&root, &cloud_id)?.unwrap_or_default();
    if room.get("sha256").is_none() {
        let pkg_bytes = cloud_store::serialize_session_package(session)?;
        let (sha, blob_path) = cloud_store::put_blob_verified(&root, &pkg_bytes)?;
        room.insert("cloudId".into(), json!(cloud_id));
        room.entry("owner".to_string())
            .or_insert_with(|| json!("owner@local.mindmap"));
        room.insert("collaborating".into(), json!(true));
        room.insert("sha256".into(), json!(sha));
        room.insert("byteSize".into(), json!(pkg_bytes.len()));
        room.insert("blobPath".into(), json!(blob_path.display().to_string()));
        room.insert("revision".into(), json!(1));
        room.insert("revisionBlobs".into(), json!({ "1": sha }));
    }

    let mut collaborators: Vec<Value> = room
        .get("collaborators")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| {
            state
                .get("collaborators")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default();

    let invite_id = format!(
        "inv-{}",
        &sha256_hex(format!("{cloud_id}:{email}").as_bytes())[..12]
    );
    let mut updated = false;
    for entry in &mut collaborators {
        if entry.get("email").and_then(Value::as_str) == Some(email.as_str()) {
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("inviteId".into(), json!(invite_id));
                obj.insert("role".into(), json!(role));
                obj.insert("status".into(), json!("invited"));
                if !message.is_empty() {
                    obj.insert("message".into(), json!(message));
                }
            }
            updated = true;
            break;
        }
    }
    if !updated {
        collaborators.push(json!({
            "inviteId": invite_id,
            "email": email,
            "role": role,
            "status": "invited",
            "message": message,
        }));
    }

    let count = collaborators.len();
    room.insert("collaborators".into(), json!(collaborators));
    collab_store::save_room(&root, &cloud_id, room)?;

    state.insert("cloudId".into(), json!(cloud_id));
    state.insert("collaborators".into(), json!(collaborators));
    save_share_state(session, state)?;

    Ok(json!({
        "inviteId": invite_id,
        "cloudId": cloud_id,
        "email": email,
        "role": role,
        "status": "invited",
        "updated": updated,
        "collaboratorCount": count,
        "persisted": true,
        "storeDir": root.display().to_string(),
    }))
}

/// 2. `share.manageAccess`：持久化跨会话访问权限管理（list/setRole/remove/transferOwner/check，支持 actor 鉴权）。
pub(super) fn share_manage_access(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = load_share_state(session);
    let cloud_id = resolve_share_cloud_id(session, &state, args);
    let mut room = collab_store::load_room(&root, &cloud_id)?.unwrap_or_default();

    let mut collaborators: Vec<Value> = room
        .get("collaborators")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| {
            state
                .get("collaborators")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default();

    if action == "check" {
        let email = text(args, "email")
            .map(str::trim)
            .filter(|s| is_valid_email(s))
            .ok_or_else(|| CommandError::BadArgs("check 需要有效的 email 参数".into()))?
            .to_lowercase();
        let perm = text(args, "permission").unwrap_or("read");
        if !matches!(perm, "read" | "write" | "admin") {
            return Err(CommandError::BadArgs(format!(
                "permission 仅支持 read/write/admin，收到 {perm}"
            )));
        }
        room.insert("collaborators".into(), json!(collaborators));
        let (allowed, role, status) = collab_store::check_permission(&room, &email, perm);
        return Ok(json!({
            "action": "check",
            "cloudId": cloud_id,
            "email": email,
            "permission": perm,
            "allowed": allowed,
            "role": role,
            "status": status,
        }));
    }

    if matches!(action, "setRole" | "remove" | "transferOwner")
        && let Some(actor) = text(args, "actor").map(str::trim).filter(|s| !s.is_empty())
    {
        let mut check_room = room.clone();
        check_room.insert("collaborators".into(), json!(collaborators));
        let (allowed, _, _) = collab_store::check_permission(&check_room, actor, "admin");
        if !allowed {
            return Err(CommandError::BadArgs(format!(
                "权限拒绝：仅所有者（owner）可执行 {action}，当前操作人 {actor} 无管理权限"
            )));
        }
    }

    match action {
        "list" => Ok(json!({
            "action": "list",
            "cloudId": cloud_id,
            "owner": room.get("owner").cloned().unwrap_or(Value::Null),
            "collaborators": collaborators,
            "count": collaborators.len(),
            "storeDir": root.display().to_string(),
        })),
        "setRole" => {
            let email = text(args, "email")
                .map(str::trim)
                .filter(|s| is_valid_email(s))
                .ok_or_else(|| CommandError::BadArgs("email 必须是有效的邮箱地址".into()))?
                .to_lowercase();
            let role = text(args, "role")
                .ok_or_else(|| CommandError::BadArgs("setRole 需要 role 参数".into()))?;
            if !ACCESS_ROLES.contains(&role) {
                return Err(CommandError::BadArgs(format!(
                    "role 仅支持 {}，收到 {role}",
                    ACCESS_ROLES.join("/")
                )));
            }
            let mut found = false;
            for entry in &mut collaborators {
                if entry.get("email").and_then(Value::as_str) == Some(email.as_str()) {
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("role".into(), json!(role));
                    }
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(CommandError::BadArgs(format!("未找到协作者 {email}")));
            }
            room.insert("cloudId".into(), json!(cloud_id));
            room.insert("collaborators".into(), json!(collaborators));
            collab_store::save_room(&root, &cloud_id, room)?;
            state.insert("cloudId".into(), json!(cloud_id));
            state.insert("collaborators".into(), json!(collaborators));
            save_share_state(session, state)?;
            Ok(json!({
                "action": "setRole",
                "cloudId": cloud_id,
                "email": email,
                "role": role,
                "count": collaborators.len(),
            }))
        }
        "remove" => {
            let email = text(args, "email")
                .map(str::trim)
                .filter(|s| is_valid_email(s))
                .ok_or_else(|| CommandError::BadArgs("email 必须是有效的邮箱地址".into()))?
                .to_lowercase();
            let owner_count = collaborators
                .iter()
                .filter(|e| e.get("role").and_then(Value::as_str) == Some("owner"))
                .count();
            let target_is_owner = collaborators.iter().any(|e| {
                e.get("email").and_then(Value::as_str) == Some(email.as_str())
                    && e.get("role").and_then(Value::as_str) == Some("owner")
            });
            if target_is_owner && owner_count <= 1 {
                return Err(CommandError::BadArgs("不能移除唯一的所有者".into()));
            }
            let before = collaborators.len();
            collaborators
                .retain(|e| e.get("email").and_then(Value::as_str) != Some(email.as_str()));
            if collaborators.len() == before {
                return Err(CommandError::BadArgs(format!("未找到协作者 {email}")));
            }
            room.insert("cloudId".into(), json!(cloud_id));
            room.insert("collaborators".into(), json!(collaborators));
            collab_store::save_room(&root, &cloud_id, room)?;
            state.insert("cloudId".into(), json!(cloud_id));
            state.insert("collaborators".into(), json!(collaborators));
            save_share_state(session, state)?;
            Ok(json!({
                "action": "remove",
                "cloudId": cloud_id,
                "email": email,
                "removed": true,
                "count": collaborators.len(),
            }))
        }
        "transferOwner" => {
            let email = text(args, "email")
                .map(str::trim)
                .filter(|s| is_valid_email(s))
                .ok_or_else(|| CommandError::BadArgs("email 必须是有效的邮箱地址".into()))?
                .to_lowercase();
            let exists = collaborators
                .iter()
                .any(|e| e.get("email").and_then(Value::as_str) == Some(email.as_str()));
            if !exists {
                return Err(CommandError::BadArgs(format!("未找到协作者 {email}")));
            }
            let prev_owner = room
                .get("owner")
                .and_then(Value::as_str)
                .map(str::to_lowercase);
            let mut prev_owner_listed = false;
            for entry in &mut collaborators {
                if let Some(obj) = entry.as_object_mut() {
                    if obj.get("email").and_then(Value::as_str) == Some(email.as_str()) {
                        obj.insert("role".into(), json!("owner"));
                        obj.insert("status".into(), json!("accepted"));
                    } else if obj.get("role").and_then(Value::as_str) == Some("owner") {
                        obj.insert("role".into(), json!("editor"));
                    }
                    if prev_owner.as_deref() == obj.get("email").and_then(Value::as_str) {
                        prev_owner_listed = true;
                    }
                }
            }
            if let Some(old) = prev_owner
                && old != email
                && old != "owner@local.mindmap"
                && !prev_owner_listed
            {
                collaborators.push(json!({
                    "email": old,
                    "role": "editor",
                    "status": "accepted",
                }));
            }
            room.insert("cloudId".into(), json!(cloud_id));
            room.insert("owner".into(), json!(email));
            room.insert("collaborators".into(), json!(collaborators));
            collab_store::save_room(&root, &cloud_id, room)?;
            state.insert("cloudId".into(), json!(cloud_id));
            state.insert("collaborators".into(), json!(collaborators));
            save_share_state(session, state)?;
            Ok(json!({
                "action": "transferOwner",
                "cloudId": cloud_id,
                "owner": email,
                "count": collaborators.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/setRole/remove/transferOwner/check，收到 {other}"
        ))),
    }
}

/// 3. `share.realtime`：实时协作开关、跨会话多端 push/pull 同步、冲突检测与无冲突合并及光标心跳。
pub(super) fn share_realtime(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("toggle");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = load_share_state(session);
    let cloud_id = resolve_share_cloud_id(session, &state, args);

    if action == "push" {
        let actor = text(args, "actor")
            .map(str::trim)
            .filter(|s| is_valid_email(s))
            .ok_or_else(|| CommandError::BadArgs("push 需要有效的 actor 邮箱".into()))?
            .to_lowercase();
        let mut room = collab_store::load_room(&root, &cloud_id)?
            .ok_or_else(|| CommandError::BadArgs(format!("未找到协作会话 {cloud_id}")))?;
        let (allowed, role, status) = collab_store::check_permission(&room, &actor, "write");
        if !allowed {
            return Err(CommandError::BadArgs(format!(
                "权限拒绝：{actor}（角色 {:?}，状态 {:?}）无权向 {cloud_id} 推送修改",
                role, status
            )));
        }

        let server_rev = room.get("revision").and_then(Value::as_u64).unwrap_or(1);
        let base_rev = index(args, "baseRevision")
            .map(|v| v as u64)
            .unwrap_or(server_rev);
        if base_rev > server_rev {
            return Err(CommandError::BadArgs(format!(
                "baseRevision ({base_rev}) 不能大于服务端版本 ({server_rev})"
            )));
        }

        let final_bytes = if base_rev == server_rev {
            cloud_store::serialize_session_package(session)?
        } else {
            let rev_blobs = room
                .get("revisionBlobs")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let base_sha = rev_blobs
                .get(&base_rev.to_string())
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    CommandError::BadArgs(format!("找不到基线版本 {base_rev} 的快照用于合并"))
                })?;
            let server_sha = room
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| CommandError::BadArgs("协作会话缺少最新快照校验摘要".into()))?;
            let base_session =
                Session::from_bytes(cloud_store::get_blob_verified(&root, base_sha)?)?;
            let mut server_session =
                Session::from_bytes(cloud_store::get_blob_verified(&root, server_sha)?)?;

            let (remote_mod, _) =
                collab_store::diff_changed_topics(base_session.doc(), server_session.doc());
            let (local_mod, _local_add) =
                collab_store::diff_changed_topics(base_session.doc(), session.doc());
            let conflicts: Vec<String> = remote_mod.intersection(&local_mod).cloned().collect();
            if !conflicts.is_empty() {
                return Ok(json!({
                    "action": "push",
                    "pushed": false,
                    "conflict": true,
                    "cloudId": cloud_id,
                    "actor": actor,
                    "baseRevision": base_rev,
                    "serverRevision": server_rev,
                    "conflictingTopics": conflicts,
                }));
            }

            let _merged_ops = collab_store::merge_non_conflicting(
                server_session.doc_mut_for_merge(),
                base_session.doc(),
                session.doc(),
            )?;
            let merged_bytes = cloud_store::serialize_session_package(&server_session)?;
            let reopened_merged = Session::from_bytes(merged_bytes.clone())?;
            session.replace_with(reopened_merged);
            merged_bytes
        };

        let (sha, blob_path) = cloud_store::put_blob_verified(&root, &final_bytes)?;
        let next_rev = server_rev + 1;
        let mut rev_blobs = room
            .get("revisionBlobs")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        rev_blobs.insert(next_rev.to_string(), json!(sha));
        let mut ops = room
            .get("ops")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        ops.push(json!({
            "revision": next_rev,
            "actor": actor,
            "sha256": sha,
            "merged": base_rev < server_rev,
            "timestampMs": cloud_store::now_ms(),
        }));
        room.insert("revision".into(), json!(next_rev));
        room.insert("sha256".into(), json!(sha));
        room.insert("byteSize".into(), json!(final_bytes.len()));
        room.insert("blobPath".into(), json!(blob_path.display().to_string()));
        room.insert("revisionBlobs".into(), Value::Object(rev_blobs));
        room.insert("ops".into(), json!(ops));
        collab_store::save_room(&root, &cloud_id, room)?;

        return Ok(json!({
            "action": "push",
            "pushed": true,
            "conflict": false,
            "merged": base_rev < server_rev,
            "cloudId": cloud_id,
            "actor": actor,
            "revision": next_rev,
            "sha256": sha,
            "byteSize": final_bytes.len(),
            "verified": true,
        }));
    }

    if action == "pull" {
        let actor = text(args, "actor")
            .map(str::trim)
            .filter(|s| is_valid_email(s))
            .ok_or_else(|| CommandError::BadArgs("pull 需要有效的 actor 邮箱".into()))?
            .to_lowercase();
        let room = collab_store::load_room(&root, &cloud_id)?
            .ok_or_else(|| CommandError::BadArgs(format!("未找到协作会话 {cloud_id}")))?;
        let (allowed, role, _) = collab_store::check_permission(&room, &actor, "read");
        if !allowed {
            return Err(CommandError::BadArgs(format!(
                "权限拒绝：{actor} 无权拉取协作会话 {cloud_id}"
            )));
        }
        if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
            return Err(CommandError::Unsaved);
        }
        let sha = room
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("协作会话缺少文档实体校验摘要".into()))?;
        let bytes = cloud_store::get_blob_verified(&root, sha)?;
        let reopened = Session::from_bytes(bytes.clone())?;
        session.replace_with(reopened);

        let rev = room.get("revision").and_then(Value::as_u64).unwrap_or(1);
        let cursors = room.get("cursors").cloned().unwrap_or_else(|| json!({}));
        let ops_count = room
            .get("ops")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        return Ok(json!({
            "action": "pull",
            "pulled": true,
            "cloudId": cloud_id,
            "actor": actor,
            "role": role,
            "revision": rev,
            "sha256": sha,
            "byteSize": bytes.len(),
            "sheets": session.doc().sheets().len(),
            "topics": session.doc().live_count(),
            "opsCount": ops_count,
            "cursors": cursors,
            "verified": true,
        }));
    }

    if action == "cursor" {
        let actor = text(args, "actor")
            .map(str::trim)
            .filter(|s| is_valid_email(s))
            .ok_or_else(|| CommandError::BadArgs("cursor 需要有效的 actor 邮箱".into()))?
            .to_lowercase();
        let topic_id = text(args, "topic")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs("cursor 需要 topic 主题 ID".into()))?;
        let mut room = collab_store::load_room(&root, &cloud_id)?
            .ok_or_else(|| CommandError::BadArgs(format!("未找到协作会话 {cloud_id}")))?;
        let (allowed, _, _) = collab_store::check_permission(&room, &actor, "read");
        if !allowed {
            return Err(CommandError::BadArgs(format!(
                "权限拒绝：{actor} 无权更新 {cloud_id} 光标状态"
            )));
        }
        let mut cursors = room
            .get("cursors")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        cursors.insert(
            actor.clone(),
            json!({ "topic": topic_id, "updatedAtMs": cloud_store::now_ms() }),
        );
        let online_count = cursors.len();
        room.insert("cursors".into(), Value::Object(cursors.clone()));
        collab_store::save_room(&root, &cloud_id, room)?;
        return Ok(json!({
            "action": "cursor",
            "cloudId": cloud_id,
            "actor": actor,
            "topic": topic_id,
            "onlineCount": online_count,
            "cursors": cursors,
        }));
    }

    if action != "toggle" && action != "status" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 toggle/status/push/pull/cursor，收到 {action}"
        )));
    }

    let mut room = collab_store::load_room(&root, &cloud_id)?.unwrap_or_default();
    let cur_enabled = room
        .get("realtime")
        .and_then(|v| v.get("enabled"))
        .and_then(Value::as_bool)
        .or_else(|| {
            state
                .get("realtime")
                .and_then(|v| v.get("enabled"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false);
    let enabled = if action == "status" {
        cur_enabled
    } else {
        flag(args, "enabled").unwrap_or(!cur_enabled)
    };
    let show_cursors = flag(args, "showCursors").unwrap_or(true);
    let presence = flag(args, "presence").unwrap_or(true);

    let online_count = if enabled {
        room.get("collaborators")
            .and_then(Value::as_array)
            .or_else(|| state.get("collaborators").and_then(Value::as_array))
            .map(Vec::len)
            .unwrap_or(0)
            + 1
    } else {
        0
    };

    let rt = json!({
        "enabled": enabled,
        "showCursors": show_cursors,
        "presence": presence,
        "onlineCount": online_count,
        "cloudId": cloud_id,
        "revision": room.get("revision").and_then(Value::as_u64).unwrap_or(0),
        "cursors": room.get("cursors").cloned().unwrap_or_else(|| json!({})),
    });
    room.insert("cloudId".into(), json!(cloud_id));
    room.insert("realtime".into(), rt.clone());
    collab_store::save_room(&root, &cloud_id, room)?;
    state.insert("cloudId".into(), json!(cloud_id));
    state.insert("realtime".into(), rt.clone());
    save_share_state(session, state)?;
    Ok(rt)
}

/// 4. `share.followView`：跟随协作者视角（指定协作者或关闭跟随）。
pub(super) fn share_follow_view(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_share_state(session);
    let enabled = flag(args, "enabled").unwrap_or(true);
    if !enabled {
        let fv = json!({
            "following": false,
            "collaborator": Value::Null,
        });
        state.insert("followView".into(), fv.clone());
        save_share_state(session, state)?;
        return Ok(fv);
    }

    let target = text(args, "collaborator")
        .or_else(|| text(args, "email"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("启用跟随时必须提供 collaborator 或 email".into()))?
        .to_lowercase();

    let exists = state
        .get("collaborators")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|e| e.get("email").and_then(Value::as_str) == Some(target.as_str()))
        });
    if !exists {
        return Err(CommandError::BadArgs(format!(
            "协作者 {target} 不在当前协作列表中"
        )));
    }

    let fv = json!({
        "following": true,
        "collaborator": target,
    });
    state.insert("followView".into(), fv.clone());
    save_share_state(session, state)?;
    Ok(fv)
}

/// 5. `share.report`：举报云端内容。
pub(super) fn share_report(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let reason = text(args, "reason").unwrap_or("other");
    if !REPORT_REASONS.contains(&reason) {
        return Err(CommandError::BadArgs(format!(
            "reason 仅支持 {}，收到 {reason}",
            REPORT_REASONS.join("/")
        )));
    }
    let detail = text(args, "detail").unwrap_or("").trim().to_string();
    let target_id = text(args, "targetId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("current-doc")
        .to_string();

    let mut state = load_share_state(session);
    let mut reports: Vec<Value> = state
        .get("reports")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let report_id = format!("rpt-{}", reports.len() + 1);
    let record = json!({
        "reportId": report_id,
        "targetId": target_id,
        "reason": reason,
        "detail": detail,
        "status": "submitted",
    });
    reports.push(record.clone());
    state.insert("reports".into(), json!(reports));
    save_share_state(session, state)?;

    Ok(json!({
        "reportId": record["reportId"],
        "targetId": target_id,
        "reason": reason,
        "status": "submitted",
        "totalReports": reports.len(),
    }))
}

/// 6. `cloud.saveToCloud`：将当前完整 `.xmind` 包持久化上传并校验 SHA-256（支持离线队列与自托管 HTTP 端点）。
pub(super) fn cloud_save_to_cloud(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let space = text(args, "space").unwrap_or("myWorks");
    if !CLOUD_SPACES.contains(&space) {
        return Err(CommandError::BadArgs(format!(
            "space 仅支持 {}，收到 {space}",
            CLOUD_SPACES.join("/")
        )));
    }
    let folder = text(args, "folder")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
        .to_string();
    let title = text(args, "title")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| default_doc_title(session));
    let team_id = text(args, "teamId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if space == "team" && team_id.is_none() {
        return Err(CommandError::BadArgs(
            "保存到团队空间时必须指定 teamId".into(),
        ));
    }

    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = cloud_store::load_index(&root)?;
    let sheet_count = session.doc().sheets().len();
    let topic_count = doc_topic_count(session);
    let pkg_bytes = cloud_store::serialize_session_package(session)?;

    // 离线模式：真实落盘到待同步队列，绝不丢失未传内容
    let offline = state
        .get("syncStatus")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "offline");

    let mut files = cloud_files(&state);
    let existing_idx = files.iter().position(|f| {
        f.get("title").and_then(Value::as_str) == Some(title.as_str())
            && f.get("space").and_then(Value::as_str) == Some(space)
            && f.get("folder").and_then(Value::as_str) == Some(folder.as_str())
            && !f.get("trashed").and_then(Value::as_bool).unwrap_or(false)
    });
    let file_id = if let Some(idx) = existing_idx {
        files[idx]
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("cloud-0")
            .to_string()
    } else {
        let seq = next_counter(&mut state, "fileSeq");
        format!("cloud-{seq}")
    };

    if offline {
        let (sha, _qpath) = cloud_store::put_queue_blob(&root, &pkg_bytes)?;
        let rev = next_counter(&mut state, "revision");
        let mut queue = cloud_store::index_pending_queue(&state);
        queue.push(json!({
            "opId": format!("q-{rev}"),
            "op": "upload",
            "fileId": file_id,
            "title": title,
            "space": space,
            "folder": folder,
            "teamId": team_id,
            "sheetCount": sheet_count,
            "topicCount": topic_count,
            "byteSize": pkg_bytes.len(),
            "sha256": sha,
            "source": "saveToCloud",
            "queuedAtMs": cloud_store::now_ms(),
        }));
        let pending_count = queue.len();
        state.insert("pendingQueue".into(), json!(queue));
        save_cloud_state(session, state)?;
        return Ok(json!({
            "fileId": file_id,
            "title": title,
            "space": space,
            "folder": folder,
            "teamId": team_id,
            "sheetCount": sheet_count,
            "topicCount": topic_count,
            "byteSize": pkg_bytes.len(),
            "sha256": sha,
            "revision": rev,
            "synced": false,
            "queued": true,
            "pendingCount": pending_count,
            "verified": true,
            "storeDir": root.display().to_string(),
            "uri": format!("xmind://cloud/files/{file_id}"),
        }));
    }

    // 在线模式：写盘 + 读回 SHA-256 校验 + 读回 ZIP 包可解析性校验（非加密包校验画布数）
    let (sha, blob_path) = cloud_store::put_blob_verified(&root, &pkg_bytes)?;
    let readback = cloud_store::get_blob_verified(&root, &sha)?;
    if let Some((pw, _)) = session.active_encryption() {
        let reopened = Session::from_bytes_with_password(readback, &pw)?;
        if reopened.doc().sheets().len() != sheet_count {
            return Err(CommandError::Io(
                "云端加密包读回校验失败：画布数不一致".into(),
            ));
        }
    } else if session.is_readable() {
        let reopened = Session::from_bytes(readback)?;
        if reopened.doc().sheets().len() != sheet_count {
            return Err(CommandError::Io("云端包读回校验失败：画布数不一致".into()));
        }
    }

    // 若配置了自托管 HTTP 端点，真实上传并核对远端回执 SHA-256
    let mut remote_synced = false;
    if let Some(ep) = cloud_store::configured_endpoint(session) {
        let token_env = cloud_store::configured_token_env(session);
        let _ = cloud_store::upload_to_http_endpoint(
            &ep,
            token_env.as_deref(),
            &cloud_store::HttpUpload {
                file_id: &file_id,
                title: &title,
                space,
                folder: &folder,
                bytes: &pkg_bytes,
                expected_sha: &sha,
            },
        )?;
        remote_synced = true;
    }

    let rev = next_counter(&mut state, "revision");
    if let Some(idx) = existing_idx {
        if let Some(obj) = files[idx].as_object_mut() {
            obj.insert("sheetCount".into(), json!(sheet_count));
            obj.insert("topicCount".into(), json!(topic_count));
            obj.insert("byteSize".into(), json!(pkg_bytes.len()));
            obj.insert("sha256".into(), json!(sha));
            obj.insert("blobPath".into(), json!(blob_path.display().to_string()));
            obj.insert("revision".into(), json!(rev));
            obj.insert("teamId".into(), json!(team_id));
            obj.insert("synced".into(), json!(true));
            obj.insert("remoteSynced".into(), json!(remote_synced));
            obj.insert("updatedAtMs".into(), json!(cloud_store::now_ms()));
        }
    } else {
        files.push(json!({
            "id": file_id,
            "title": title,
            "space": space,
            "folder": folder,
            "teamId": team_id,
            "sheetCount": sheet_count,
            "topicCount": topic_count,
            "byteSize": pkg_bytes.len(),
            "sha256": sha,
            "blobPath": blob_path.display().to_string(),
            "starred": false,
            "trashed": false,
            "revision": rev,
            "source": "saveToCloud",
            "synced": true,
            "remoteSynced": remote_synced,
            "updatedAtMs": cloud_store::now_ms(),
        }));
    }

    state.insert("files".into(), json!(files));
    state.insert("lastSyncedFileId".into(), json!(file_id));
    save_cloud_state(session, state)?;

    Ok(json!({
        "fileId": file_id,
        "title": title,
        "space": space,
        "folder": folder,
        "teamId": team_id,
        "sheetCount": sheet_count,
        "topicCount": topic_count,
        "byteSize": pkg_bytes.len(),
        "sha256": sha,
        "revision": rev,
        "synced": true,
        "remoteSynced": remote_synced,
        "verified": true,
        "storeDir": root.display().to_string(),
        "uri": format!("xmind://cloud/files/{file_id}"),
    }))
}

/// 7. `cloud.uploadLocal`：读取本地文件完整字节并上传到团队空间，落盘/远端校验 SHA-256。
pub(super) fn cloud_upload_local(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let team_id = text(args, "teamId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("teamId 不能为空".into()))?
        .to_string();
    let path_str = text(args, "path")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let folder = text(args, "folder")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
        .to_string();

    let (title, raw_bytes, sheet_count, topic_count) = if let Some(ref p) = path_str {
        let path = Path::new(p);
        let bytes = std::fs::read(path)
            .map_err(|e| CommandError::BadArgs(format!("无法读取本地文件 {p}: {e}")))?;
        let name = text(args, "title")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("uploaded")
                    .to_string()
            });
        // 若是合法 `.xmind` 包则解析真实画布与主题数，否则按原始二进制文件保留字节
        let (sc, tc) = Session::from_bytes(bytes.clone())
            .ok()
            .filter(Session::is_readable)
            .map(|parsed| (parsed.doc().sheets().len(), parsed.doc().live_count()))
            .unwrap_or((session.doc().sheets().len(), doc_topic_count(session)));
        (name, bytes, sc, tc)
    } else {
        let name = text(args, "title")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default_doc_title(session));
        let bytes = cloud_store::serialize_session_package(session)?;
        (
            name,
            bytes,
            session.doc().sheets().len(),
            doc_topic_count(session),
        )
    };

    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = cloud_store::load_index(&root)?;
    let seq = next_counter(&mut state, "fileSeq");
    let rev = next_counter(&mut state, "revision");
    let file_id = format!("cloud-{seq}");
    let byte_size = raw_bytes.len() as u64;

    let (sha, blob_path) = cloud_store::put_blob_verified(&root, &raw_bytes)?;
    let readback = cloud_store::get_blob_verified(&root, &sha)?;
    if readback.len() != raw_bytes.len() {
        return Err(CommandError::Io("上传后读回字节数不一致".into()));
    }

    let mut remote_synced = false;
    if let Some(ep) = cloud_store::configured_endpoint(session) {
        let token_env = cloud_store::configured_token_env(session);
        let _ = cloud_store::upload_to_http_endpoint(
            &ep,
            token_env.as_deref(),
            &cloud_store::HttpUpload {
                file_id: &file_id,
                title: &title,
                space: "team",
                folder: &folder,
                bytes: &raw_bytes,
                expected_sha: &sha,
            },
        )?;
        remote_synced = true;
    }

    let mut files = cloud_files(&state);
    files.push(json!({
        "id": file_id,
        "title": title,
        "space": "team",
        "folder": folder,
        "teamId": team_id,
        "byteSize": byte_size,
        "sha256": sha,
        "blobPath": blob_path.display().to_string(),
        "localPath": path_str,
        "sheetCount": sheet_count,
        "topicCount": topic_count,
        "starred": false,
        "trashed": false,
        "revision": rev,
        "source": "uploadLocal",
        "synced": true,
        "remoteSynced": remote_synced,
        "updatedAtMs": cloud_store::now_ms(),
    }));
    state.insert("files".into(), json!(files));
    save_cloud_state(session, state)?;

    Ok(json!({
        "fileId": file_id,
        "title": title,
        "teamId": team_id,
        "folder": folder,
        "byteSize": byte_size,
        "sha256": sha,
        "verified": true,
        "remoteSynced": remote_synced,
        "storeDir": root.display().to_string(),
        "uploaded": true,
    }))
}

/// 8. `cloud.myWorks`：我的导图（列表、文件夹、搜索、排序、下载与打开恢复）。
pub(super) fn cloud_my_works(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = cloud_store::load_index(&root)?;
    let mut folders: Vec<String> = state
        .get("folders")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| vec!["/".to_string()]);

    if action == "createFolder" {
        let name = text(args, "folder")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs("createFolder 需要非空的 folder 参数".into()))?;
        let normalized = if name.starts_with('/') {
            name.to_string()
        } else {
            format!("/{name}")
        };
        if !folders.contains(&normalized) {
            folders.push(normalized.clone());
        }
        state.insert("folders".into(), json!(folders));
        save_cloud_state(session, state)?;
        return Ok(json!({
            "action": "createFolder",
            "folder": normalized,
            "folders": folders,
        }));
    }

    if action == "download" || action == "open" {
        let file_id = text(args, "fileId")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs(format!("{action} 需要 fileId 参数")))?;
        let record = cloud_files(&state)
            .into_iter()
            .find(|f| f.get("id").and_then(Value::as_str) == Some(file_id))
            .ok_or_else(|| CommandError::BadArgs(format!("未找到云端文件 {file_id}")))?;
        if record
            .get("trashed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(CommandError::BadArgs(format!(
                "文件 {file_id} 在回收站中，请先还原再打开或下载"
            )));
        }
        let sha = record
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs(format!("云端文件 {file_id} 缺少实体校验摘要")))?;
        let bytes = cloud_store::get_blob_verified(&root, sha)?;

        if action == "download" {
            let out_path = text(args, "path")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("download 需要 path 输出路径".into()))?;
            let target = Path::new(out_path);
            if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            let overwrite = flag(args, "overwrite") == Some(true);
            store::write_file(target, &bytes, overwrite)?;
            return Ok(json!({
                "action": "download",
                "fileId": file_id,
                "path": out_path,
                "byteSize": bytes.len(),
                "sha256": sha,
                "verified": true,
            }));
        }

        if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
            return Err(CommandError::Unsaved);
        }
        let reopened = Session::from_bytes(bytes.clone())?;
        session.replace_with(reopened);
        return Ok(json!({
            "action": "open",
            "fileId": file_id,
            "byteSize": bytes.len(),
            "sha256": sha,
            "verified": true,
            "sheets": session.doc().sheets().len(),
            "topics": session.doc().live_count(),
        }));
    }

    if action != "list" && action != "search" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 list/search/createFolder/download/open，收到 {action}"
        )));
    }

    let folder_filter = text(args, "folder")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let query = text(args, "query")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let sort = text(args, "sort").unwrap_or("updated");
    if !["name", "updated", "sheets"].contains(&sort) {
        return Err(CommandError::BadArgs(format!(
            "sort 仅支持 name/updated/sheets，收到 {sort}"
        )));
    }
    let desc = text(args, "order").unwrap_or("desc") == "desc";

    let mut items: Vec<Value> = cloud_files(&state)
        .into_iter()
        .filter(|f| !f.get("trashed").and_then(Value::as_bool).unwrap_or(false))
        .filter(|f| {
            folder_filter.is_none_or(|fld| f.get("folder").and_then(Value::as_str) == Some(fld))
        })
        .filter(|f| {
            query.as_ref().is_none_or(|q| {
                f.get("title")
                    .and_then(Value::as_str)
                    .map(str::to_lowercase)
                    .is_some_and(|t| t.contains(q))
            })
        })
        .collect();

    items.sort_by(|a, b| {
        let ord = match sort {
            "name" => {
                let sa = a.get("title").and_then(Value::as_str).unwrap_or("");
                let sb = b.get("title").and_then(Value::as_str).unwrap_or("");
                sa.cmp(sb)
            }
            "sheets" => {
                let na = a.get("sheetCount").and_then(Value::as_u64).unwrap_or(0);
                let nb = b.get("sheetCount").and_then(Value::as_u64).unwrap_or(0);
                na.cmp(&nb)
            }
            _ => {
                let ra = a.get("revision").and_then(Value::as_u64).unwrap_or(0);
                let rb = b.get("revision").and_then(Value::as_u64).unwrap_or(0);
                ra.cmp(&rb)
            }
        };
        if desc { ord.reverse() } else { ord }
    });

    Ok(json!({
        "action": action,
        "folders": folders,
        "files": items,
        "count": items.len(),
        "sort": sort,
    }))
}

/// 9. `cloud.starred`：收藏或取消收藏云端导图，或列出收藏列表。
pub(super) fn cloud_starred(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_cloud_state(session);
    let mut files = cloud_files(&state);
    let file_id = text(args, "fileId")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let action = text(args, "action").unwrap_or(if file_id.is_some() { "toggle" } else { "list" });

    if action == "list" {
        let starred: Vec<Value> = files
            .into_iter()
            .filter(|f| {
                f.get("starred").and_then(Value::as_bool).unwrap_or(false)
                    && !f.get("trashed").and_then(Value::as_bool).unwrap_or(false)
            })
            .collect();
        return Ok(json!({
            "action": "list",
            "files": starred,
            "count": starred.len(),
        }));
    }

    let id = file_id.ok_or_else(|| CommandError::BadArgs(format!("{action} 需要 fileId 参数")))?;
    let mut new_val = None;
    for entry in &mut files {
        if entry.get("id").and_then(Value::as_str) == Some(id) {
            let cur = entry
                .get("starred")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let next = match action {
                "add" => true,
                "remove" => false,
                "toggle" => !cur,
                other => {
                    return Err(CommandError::BadArgs(format!(
                        "action 仅支持 list/add/remove/toggle，收到 {other}"
                    )));
                }
            };
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("starred".into(), json!(next));
            }
            new_val = Some(next);
            break;
        }
    }

    let starred = new_val.ok_or_else(|| CommandError::BadArgs(format!("未找到云端文件 {id}")))?;
    state.insert("files".into(), json!(files));
    save_cloud_state(session, state)?;

    Ok(json!({
        "action": action,
        "fileId": id,
        "starred": starred,
    }))
}

/// 10. `cloud.trash`：持久化云端回收站（list/move/restore/delete/empty，恢复前校验实体完好，彻底删除回收无引用 blob）。
pub(super) fn cloud_trash(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = cloud_store::load_index(&root)?;
    let mut files = cloud_files(&state);

    match action {
        "list" => {
            let trashed: Vec<Value> = files
                .into_iter()
                .filter(|f| f.get("trashed").and_then(Value::as_bool).unwrap_or(false))
                .collect();
            Ok(json!({
                "action": "list",
                "files": trashed,
                "count": trashed.len(),
                "storeDir": root.display().to_string(),
            }))
        }
        "move" | "restore" => {
            let id = text(args, "fileId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs(format!("{action} 需要 fileId 参数")))?;
            let trashed_flag = action == "move";
            let mut found = false;
            let mut verified_bytes: Option<usize> = None;
            for entry in &mut files {
                if entry.get("id").and_then(Value::as_str) == Some(id) {
                    if !trashed_flag && let Some(sha) = entry.get("sha256").and_then(Value::as_str)
                    {
                        // 恢复前强制验证对应实体 blob 存在且 SHA-256 完好
                        verified_bytes = Some(cloud_store::verify_blob_exists(&root, sha)?);
                    }
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("trashed".into(), json!(trashed_flag));
                        if trashed_flag {
                            obj.insert("trashedAtMs".into(), json!(cloud_store::now_ms()));
                        } else {
                            obj.remove("trashedAtMs");
                        }
                    }
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(CommandError::BadArgs(format!("未找到云端文件 {id}")));
            }
            state.insert("files".into(), json!(files));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": action,
                "fileId": id,
                "trashed": trashed_flag,
                "verified": !trashed_flag && verified_bytes.is_some(),
                "byteSize": verified_bytes,
                "storeDir": root.display().to_string(),
            }))
        }
        "delete" => {
            let id = text(args, "fileId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("delete 需要 fileId 参数".into()))?;
            let before = files.len();
            files.retain(|f| f.get("id").and_then(Value::as_str) != Some(id));
            if files.len() == before {
                return Err(CommandError::BadArgs(format!("未找到云端文件 {id}")));
            }
            state.insert("files".into(), json!(files));
            let gc_removed = cloud_store::gc_unreferenced_blobs(&root, &state);
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "delete",
                "fileId": id,
                "deleted": true,
                "reclaimedBlobs": gc_removed,
            }))
        }
        "empty" => {
            let before = files.len();
            files.retain(|f| !f.get("trashed").and_then(Value::as_bool).unwrap_or(false));
            let removed = before - files.len();
            state.insert("files".into(), json!(files));
            let gc_removed = cloud_store::gc_unreferenced_blobs(&root, &state);
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "empty",
                "removedCount": removed,
                "reclaimedBlobs": gc_removed,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/move/restore/delete/empty，收到 {other}"
        ))),
    }
}
