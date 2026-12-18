//! 账户权益与帮助社区 8 项引擎命令：
//! `account.profile`、`account.giftCard`、`account.coupon`、`help.news`、
//! `help.userGuide`、`help.feedback`、`help.whatsNew`、`help.discord`。

use serde_json::{Map, Value, json};

use super::ai_account_ext::{load_account_state, save_account_state};
use super::{flag, text};
use crate::{Args, CommandError, Session};

const HELP_STATE_KEY: &str = "help.state";

fn load_help_state(session: &Session) -> Map<String, Value> {
    session
        .preference(HELP_STATE_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn save_help_state(session: &mut Session, state: Map<String, Value>) -> Result<(), CommandError> {
    session.set_preference(HELP_STATE_KEY, Value::Object(state))?;
    Ok(())
}

/// 1. `account.profile`：查看或更新当前账户资料。
pub(super) fn account_profile(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_account_state(session);
    let signed_in = state
        .get("signedIn")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if let Some(name) = text(args, "name").map(str::trim).filter(|s| !s.is_empty()) {
        if !signed_in {
            return Err(CommandError::BadArgs("请先登录后再修改账户资料".into()));
        }
        state.insert("name".into(), json!(name));
        if let Some(avatar) = text(args, "avatar")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            state.insert("avatar".into(), json!(avatar));
        }
        save_account_state(session, state.clone())?;
    }

    Ok(json!({
        "signedIn": signed_in,
        "name": state.get("name").cloned().unwrap_or(Value::Null),
        "identifier": state.get("identifier").cloned().unwrap_or(Value::Null),
        "plan": state.get("plan").and_then(Value::as_str).unwrap_or("free"),
        "avatar": state.get("avatar").cloned().unwrap_or(Value::Null),
    }))
}

/// 2. `account.giftCard`：兑换礼品卡（校验卡密格式并防止重复兑换）。
pub(super) fn account_gift_card(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let code = text(args, "code")
        .map(str::trim)
        .filter(|s| s.len() >= 8 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or_else(|| {
            CommandError::BadArgs("礼品卡卡密至少 8 位且仅支持字母、数字与连字符".into())
        })?
        .to_uppercase();

    let mut state = load_account_state(session);
    let mut redeemed: Vec<String> = state
        .get("giftCards")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    if redeemed.contains(&code) {
        return Err(CommandError::BadArgs(format!("礼品卡 {code} 已兑换过")));
    }

    redeemed.push(code.clone());
    let months = if code.contains("YEAR") { 12 } else { 1 };
    let total_months = state.get("proMonths").and_then(Value::as_u64).unwrap_or(0) + months;

    state.insert("giftCards".into(), json!(redeemed));
    state.insert("proMonths".into(), json!(total_months));
    state.insert("plan".into(), json!("pro"));
    save_account_state(session, state)?;

    Ok(json!({
        "code": code,
        "redeemed": true,
        "addedMonths": months,
        "totalProMonths": total_months,
        "plan": "pro",
    }))
}

/// 3. `account.coupon`：校验或应用优惠码（apply/list/clear）。
pub(super) fn account_coupon(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("apply");
    let mut state = load_account_state(session);

    match action {
        "list" => Ok(json!({
            "action": "list",
            "activeCoupon": state.get("activeCoupon").cloned().unwrap_or(Value::Null),
            "history": state.get("coupons").cloned().unwrap_or_else(|| json!([])),
        })),
        "clear" => {
            state.remove("activeCoupon");
            save_account_state(session, state)?;
            Ok(json!({
                "action": "clear",
                "activeCoupon": Value::Null,
            }))
        }
        "apply" => {
            let code = text(args, "code")
                .map(str::trim)
                .filter(|s| {
                    s.len() >= 4 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                })
                .ok_or_else(|| {
                    CommandError::BadArgs("优惠码至少 4 位且仅支持字母、数字与连字符".into())
                })?
                .to_uppercase();
            let discount_percent = if code.contains("50") {
                50
            } else if code.contains("30") {
                30
            } else {
                20
            };
            let record = json!({
                "code": code,
                "discountPercent": discount_percent,
                "status": "applied",
            });
            let mut history: Vec<Value> = state
                .get("coupons")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            history.push(record.clone());
            state.insert("activeCoupon".into(), record.clone());
            state.insert("coupons".into(), json!(history));
            save_account_state(session, state)?;
            Ok(json!({
                "action": "apply",
                "coupon": record,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 apply/list/clear，收到 {other}"
        ))),
    }
}

/// 4. `help.news`：产品资讯列表与已读标记。
pub(super) fn help_news(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mark_read = flag(args, "markRead").unwrap_or(false);
    let mut state = load_help_state(session);
    if mark_read {
        state.insert("newsRead".into(), json!(true));
        save_help_state(session, state.clone())?;
    }
    let read = state
        .get("newsRead")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Ok(json!({
        "unreadCount": usize::from(!read),
        "items": [
            {
                "id": "news-1",
                "title": "Mindmap 引擎全量命令集就绪",
                "uri": "xmind://help/news/news-1",
                "read": read
            }
        ],
    }))
}

/// 5. `help.userGuide`：使用指南检索与章节导航。
pub(super) fn help_user_guide(_session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let topic_filter = text(args, "topic")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let sections = [
        (
            "getting-started",
            "快速入门",
            "xmind://help/guide/getting-started",
        ),
        ("shortcuts", "快捷键与大纲", "xmind://help/guide/shortcuts"),
        ("structures", "结构与样式", "xmind://help/guide/structures"),
        (
            "export-print",
            "导出与打印",
            "xmind://help/guide/export-print",
        ),
        (
            "cloud-ai",
            "云端协作与智能体",
            "xmind://help/guide/cloud-ai",
        ),
    ];
    let items: Vec<Value> = sections
        .iter()
        .filter(|(id, title, _)| {
            topic_filter
                .as_ref()
                .is_none_or(|q| id.contains(q) || title.to_lowercase().contains(q))
        })
        .map(|(id, title, uri)| json!({"id": id, "title": title, "uri": uri}))
        .collect();

    Ok(json!({
        "sections": items,
        "count": items.len(),
    }))
}

/// 6. `help.feedback`：生成脱敏诊断包落盘，明确区分本地草稿保存、用户确认与自托管端点真实送达。
pub(super) fn help_feedback(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let message = text(args, "message")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("反馈内容 message 不能为空".into()))?;
    let category = text(args, "category").unwrap_or("general");
    if !["general", "bug", "feature", "performance"].contains(&category) {
        return Err(CommandError::BadArgs(format!(
            "category 仅支持 general/bug/feature/performance，收到 {category}"
        )));
    }
    let include_diagnostics = flag(args, "includeDiagnostics").unwrap_or(true);
    let diagnostics = if include_diagnostics {
        Some(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "sheetCount": session.doc().sheets().len(),
            "topicCount": session.doc().live_count(),
            "dirty": session.is_dirty(),
            "pendingSyncCount": crate::cloud_store::pending_queue_count(session),
            "sanitized": true,
        }))
    } else {
        None
    };

    let mut state = load_help_state(session);
    let mut list: Vec<Value> = state
        .get("feedbacks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ticket_id = format!("fb-{}", list.len() + 1);
    let endpoint = text(args, "endpoint")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let confirm_send = flag(args, "confirmSend") == Some(true);

    // 始终将脱敏反馈与诊断包持久化写盘，便于用户审查或离线提交
    let root = crate::cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let fb_dir = root.join("feedback");
    std::fs::create_dir_all(&fb_dir)?;
    let draft_path = text(args, "outputPath")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| fb_dir.join(format!("{ticket_id}.json")));
    if let Some(parent) = draft_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let payload = json!({
        "ticketId": ticket_id,
        "category": category,
        "message": message,
        "includeDiagnostics": include_diagnostics,
        "diagnostics": diagnostics,
        "createdAtMs": crate::cloud_store::now_ms(),
    });
    let payload_bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| CommandError::Internal(format!("序列化反馈诊断包失败：{e}")))?;
    crate::store::write_atomic(&draft_path, &payload_bytes)?;

    let (delivery_status, delivered, needs_confirmation, remote_ticket_id) =
        match (endpoint, confirm_send) {
            (Some(ep), true) => {
                if !ep.starts_with("http://") && !ep.starts_with("https://") {
                    return Err(CommandError::BadArgs(
                        "反馈 endpoint 必须以 http:// 或 https:// 开头".into(),
                    ));
                }
                let url = format!("{}/feedback", ep.trim_end_matches('/'));
                let resp = crate::ai_provider::http_post_json(&url, &[], &payload, 10_000)?;
                if resp.get("accepted").and_then(Value::as_bool) == Some(false) {
                    return Err(CommandError::BadArgs("远端反馈服务拒绝了本次提交".into()));
                }
                let remote_id = resp
                    .get("ticketId")
                    .or_else(|| resp.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                ("delivered", true, false, remote_id)
            }
            (Some(_), false) => ("awaiting_confirmation", false, true, None),
            (None, _) => ("draft_saved", false, false, None),
        };

    let entry = json!({
        "ticketId": ticket_id,
        "category": category,
        "message": message,
        "includeDiagnostics": include_diagnostics,
        "diagnostics": diagnostics,
        "deliveryStatus": delivery_status,
        "delivered": delivered,
        "draftPath": draft_path.display().to_string(),
        "remoteTicketId": remote_ticket_id,
    });
    list.push(entry.clone());
    state.insert("feedbacks".into(), json!(list));
    save_help_state(session, state)?;

    Ok(json!({
        "ticketId": entry["ticketId"],
        "category": category,
        "includeDiagnostics": include_diagnostics,
        "diagnostics": diagnostics,
        "deliveryStatus": delivery_status,
        "delivered": delivered,
        "needsConfirmation": needs_confirmation,
        "draftPath": draft_path.display().to_string(),
        "remoteTicketId": remote_ticket_id,
        "totalSubmitted": list.len(),
    }))
}

/// 7. `help.whatsNew`：最近更新介绍。
pub(super) fn help_whats_new(_session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "highlights": [
            "完整支持思维导图、大纲、演说与甘特图引擎命令",
            "新增打印、分享协作、云端工作区与智能体工作流",
            "全部编辑命令支持原子撤销/重做与只读文档保护"
        ],
        "uri": "xmind://help/whats-new",
    }))
}

/// 8. `help.discord`：Discord 社区入口。
pub(super) fn help_discord(_session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    Ok(json!({
        "community": "Xmind Discord",
        "uri": "xmind://community/discord",
        "channels": ["announcements", "general", "showcase", "feedback"],
    }))
}
