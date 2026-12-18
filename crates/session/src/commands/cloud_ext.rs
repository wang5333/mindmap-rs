//! 分享协作深化与云端文件管理 10 项引擎命令：
//! `share.invite`、`share.manageAccess`、`share.realtime`、`share.followView`、
//! `share.report`、`cloud.saveToCloud`、`cloud.uploadLocal`、`cloud.myWorks`、
//! `cloud.starred`、`cloud.trash`。
//!
//! 协作状态复用 `share.state`，云端工作区状态持久化在偏好键 `cloud.state` 下。

use serde_json::{Map, Value, json};

use super::share_ext::{is_valid_email, load_share_state, save_share_state};
use super::{flag, text};
use crate::{Args, CommandError, Session};

pub(super) const CLOUD_STATE_KEY: &str = "cloud.state";

const COLLAB_ROLES: &[&str] = &["editor", "viewer"];
const ACCESS_ROLES: &[&str] = &["owner", "editor", "viewer"];
const REPORT_REASONS: &[&str] = &["spam", "copyright", "abuse", "inappropriate", "other"];
const CLOUD_SPACES: &[&str] = &["myWorks", "team"];

pub(super) fn load_cloud_state(session: &Session) -> Map<String, Value> {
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
    session.set_preference(CLOUD_STATE_KEY, Value::Object(state))?;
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

/// 1. `share.invite`：邀请协作者（邮箱、角色：editor/viewer）。
pub(super) fn share_invite(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let email = text(args, "email")
        .map(str::trim)
        .filter(|s| is_valid_email(s))
        .ok_or_else(|| CommandError::BadArgs("email 必须是有效的邮箱地址".into()))?
        .to_lowercase();
    let role = text(args, "role").unwrap_or("viewer");
    if !COLLAB_ROLES.contains(&role) {
        return Err(CommandError::BadArgs(format!(
            "role 仅支持 {}，收到 {role}",
            COLLAB_ROLES.join("/")
        )));
    }
    let message = text(args, "message").unwrap_or("");

    let mut state = load_share_state(session);
    let mut collaborators: Vec<Value> = state
        .get("collaborators")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut updated = false;
    for entry in &mut collaborators {
        if entry.get("email").and_then(Value::as_str) == Some(email.as_str()) {
            if let Some(obj) = entry.as_object_mut() {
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
            "email": email,
            "role": role,
            "status": "invited",
            "message": message,
        }));
    }

    let count = collaborators.len();
    state.insert("collaborators".into(), json!(collaborators));
    save_share_state(session, state)?;

    Ok(json!({
        "email": email,
        "role": role,
        "updated": updated,
        "collaboratorCount": count,
    }))
}

/// 2. `share.manageAccess`：管理访问权限（list/setRole/remove/transferOwner）。
pub(super) fn share_manage_access(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_share_state(session);
    let mut collaborators: Vec<Value> = state
        .get("collaborators")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" => Ok(json!({
            "action": "list",
            "collaborators": collaborators,
            "count": collaborators.len(),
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
            state.insert("collaborators".into(), json!(collaborators));
            save_share_state(session, state)?;
            Ok(json!({
                "action": "setRole",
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
            state.insert("collaborators".into(), json!(collaborators));
            save_share_state(session, state)?;
            Ok(json!({
                "action": "remove",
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
            for entry in &mut collaborators {
                if let Some(obj) = entry.as_object_mut() {
                    if obj.get("email").and_then(Value::as_str) == Some(email.as_str()) {
                        obj.insert("role".into(), json!("owner"));
                    } else if obj.get("role").and_then(Value::as_str) == Some("owner") {
                        obj.insert("role".into(), json!("editor"));
                    }
                }
            }
            state.insert("collaborators".into(), json!(collaborators));
            save_share_state(session, state)?;
            Ok(json!({
                "action": "transferOwner",
                "owner": email,
                "count": collaborators.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/setRole/remove/transferOwner，收到 {other}"
        ))),
    }
}

/// 3. `share.realtime`：实时协作开关与光标/在线状态配置。
pub(super) fn share_realtime(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_share_state(session);
    let cur_enabled = state
        .get("realtime")
        .and_then(|v| v.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!cur_enabled);
    let show_cursors = flag(args, "showCursors").unwrap_or(true);
    let presence = flag(args, "presence").unwrap_or(true);

    let online_count = if enabled {
        state
            .get("collaborators")
            .and_then(Value::as_array)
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
    });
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

/// 6. `cloud.saveToCloud`：保存当前导图到云端（我的导图 / 团队空间）。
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

    let sheet_count = session.doc().sheets().len();
    let topic_count = doc_topic_count(session);

    let mut state = load_cloud_state(session);
    let mut files = cloud_files(&state);
    let rev = next_counter(&mut state, "revision");

    let existing_idx = files.iter().position(|f| {
        f.get("title").and_then(Value::as_str) == Some(title.as_str())
            && f.get("space").and_then(Value::as_str) == Some(space)
            && f.get("folder").and_then(Value::as_str) == Some(folder.as_str())
            && !f.get("trashed").and_then(Value::as_bool).unwrap_or(false)
    });

    let file_id = if let Some(idx) = existing_idx {
        let id = files[idx]
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("cloud-0")
            .to_string();
        if let Some(obj) = files[idx].as_object_mut() {
            obj.insert("sheetCount".into(), json!(sheet_count));
            obj.insert("topicCount".into(), json!(topic_count));
            obj.insert("revision".into(), json!(rev));
            obj.insert("teamId".into(), json!(team_id));
        }
        id
    } else {
        let seq = next_counter(&mut state, "fileSeq");
        let id = format!("cloud-{seq}");
        files.push(json!({
            "id": id,
            "title": title,
            "space": space,
            "folder": folder,
            "teamId": team_id,
            "sheetCount": sheet_count,
            "topicCount": topic_count,
            "starred": false,
            "trashed": false,
            "revision": rev,
            "source": "saveToCloud",
        }));
        id
    };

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
        "revision": rev,
        "uri": format!("xmind://cloud/files/{file_id}"),
    }))
}

/// 7. `cloud.uploadLocal`：上传本地文件到团队空间。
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

    let (title, byte_size) = if let Some(ref p) = path_str {
        let path = std::path::Path::new(p);
        let meta = std::fs::metadata(path)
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
        (name, meta.len())
    } else {
        let name = text(args, "title")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default_doc_title(session));
        (name, 0)
    };

    let mut state = load_cloud_state(session);
    let seq = next_counter(&mut state, "fileSeq");
    let rev = next_counter(&mut state, "revision");
    let file_id = format!("cloud-{seq}");
    let mut files = cloud_files(&state);
    files.push(json!({
        "id": file_id,
        "title": title,
        "space": "team",
        "folder": folder,
        "teamId": team_id,
        "byteSize": byte_size,
        "localPath": path_str,
        "sheetCount": session.doc().sheets().len(),
        "topicCount": doc_topic_count(session),
        "starred": false,
        "trashed": false,
        "revision": rev,
        "source": "uploadLocal",
    }));
    state.insert("files".into(), json!(files));
    save_cloud_state(session, state)?;

    Ok(json!({
        "fileId": file_id,
        "title": title,
        "teamId": team_id,
        "folder": folder,
        "byteSize": byte_size,
        "uploaded": true,
    }))
}

/// 8. `cloud.myWorks`：我的导图（列表、文件夹、搜索、排序）。
pub(super) fn cloud_my_works(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_cloud_state(session);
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

    if action != "list" && action != "search" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 list/search/createFolder，收到 {action}"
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

/// 10. `cloud.trash`：回收站（list/move/restore/delete/empty）。
pub(super) fn cloud_trash(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_cloud_state(session);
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
            }))
        }
        "move" | "restore" => {
            let id = text(args, "fileId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs(format!("{action} 需要 fileId 参数")))?;
            let trashed_flag = action == "move";
            let mut found = false;
            for entry in &mut files {
                if entry.get("id").and_then(Value::as_str) == Some(id) {
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("trashed".into(), json!(trashed_flag));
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
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "delete",
                "fileId": id,
                "deleted": true,
            }))
        }
        "empty" => {
            let before = files.len();
            files.retain(|f| !f.get("trashed").and_then(Value::as_bool).unwrap_or(false));
            let removed = before - files.len();
            state.insert("files".into(), json!(files));
            save_cloud_state(session, state)?;
            Ok(json!({
                "action": "empty",
                "removedCount": removed,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/move/restore/delete/empty，收到 {other}"
        ))),
    }
}
