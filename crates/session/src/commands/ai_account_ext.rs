//! AI 图像处理、开发工具与账号登录 10 项引擎命令：
//! `ai.illustration`、`ai.credits`、`ai.mapRefine`、`ai.reorganize`、
//! `ai.removeImageBackground`、`ai.thinking`、`ai.mcp`、`ai.cli`、
//! `account.signIn`、`account.signOut`。

use mm_model::Op;
use serde_json::{Map, Value, json};

use super::cloud_ai_ext::{load_ai_state, save_ai_state};
use super::fields::{Owner, object_field, set_field};
use super::share_ext::is_valid_email;
use super::{flag, index, required_topic, sheet, text, topic};
use crate::{Args, CommandError, Session};

pub(super) const ACCOUNT_STATE_KEY: &str = "account.state";

const ILLUSTRATION_STYLES: &[&str] = &["flat", "handDrawn", "3d", "minimal", "watercolor"];
const SIGN_IN_METHODS: &[&str] = &["email", "phone", "account", "google", "apple"];

pub(super) fn load_account_state(session: &Session) -> Map<String, Value> {
    session
        .preference(ACCOUNT_STATE_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn save_account_state(
    session: &mut Session,
    state: Map<String, Value>,
) -> Result<(), CommandError> {
    session.set_preference(ACCOUNT_STATE_KEY, Value::Object(state))?;
    Ok(())
}

/// 1. `ai.illustration`：为主题生成配图 / 生成图片（写入 `image` 字段，可撤销）。
pub(super) fn ai_illustration(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let target = required_topic(session, args, "topic")?;
    let style = text(args, "style").unwrap_or("flat");
    if !ILLUSTRATION_STYLES.contains(&style) {
        return Err(CommandError::BadArgs(format!(
            "style 仅支持 {}，收到 {style}",
            ILLUSTRATION_STYLES.join("/")
        )));
    }
    let prompt = text(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || {
                session
                    .doc()
                    .topic(target)
                    .map(|t| t.title_str().to_string())
                    .unwrap_or_else(|| "illustration".to_string())
            },
            str::to_string,
        );
    let width = index(args, "width").unwrap_or(240).clamp(32, 2048);
    let height = index(args, "height").unwrap_or(180).clamp(32, 2048);
    let asset_id = session.fresh_id();
    let src = format!("xmind://ai-generated/{style}/{asset_id}.png");

    let image_val = json!({
        "src": src,
        "width": width,
        "height": height,
        "aiGenerated": true,
        "style": style,
        "prompt": prompt,
    });
    set_field(session, Owner::Topic(target), "image", Some(image_val))?;

    Ok(json!({
        "src": src,
        "style": style,
        "prompt": prompt,
        "width": width,
        "height": height,
    }))
}

/// 2. `ai.credits`：AI 点数查看与购买（status/purchase/consume）。
pub(super) fn ai_credits(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("status");
    let mut state = load_ai_state(session);
    let balance = state.get("credits").and_then(Value::as_u64).unwrap_or(100);

    match action {
        "status" => Ok(json!({
            "action": "status",
            "balance": balance,
            "packages": [
                {"id": "pack-500", "credits": 500},
                {"id": "pack-2000", "credits": 2000},
                {"id": "pack-5000", "credits": 5000}
            ],
        })),
        "purchase" => {
            let amount = index(args, "amount").unwrap_or(500);
            if amount == 0 || amount > 100_000 {
                return Err(CommandError::BadArgs("amount 须在 1 到 100000 之间".into()));
            }
            let next = balance.saturating_add(amount as u64);
            state.insert("credits".into(), json!(next));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "purchase",
                "added": amount,
                "balance": next,
            }))
        }
        "consume" => {
            let amount = index(args, "amount").unwrap_or(1);
            if amount == 0 {
                return Err(CommandError::BadArgs("amount 必须大于 0".into()));
            }
            if (amount as u64) > balance {
                return Err(CommandError::BadArgs("AI 点数余额不足".into()));
            }
            let next = balance - (amount as u64);
            state.insert("credits".into(), json!(next));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "consume",
                "consumed": amount,
                "balance": next,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 status/purchase/consume，收到 {other}"
        ))),
    }
}

/// 3. `ai.mapRefine`：导图精修（规范化空白/去重冗余空格，支持自动或输入提示，可撤销）。
pub(super) fn ai_map_refine(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let root_key = match topic(session, args, "topic")? {
        Some(k) => k,
        None => {
            let idx = sheet(session, args)?;
            session.doc().sheets()[idx].root
        }
    };
    let prompt = text(args, "prompt").unwrap_or("").trim().to_string();
    let keys: Vec<_> = session.doc().walk(root_key).collect();
    let mut refined = 0usize;

    for key in keys {
        let Some(orig) = session.doc().topic(key).and_then(|t| t.title.clone()) else {
            continue;
        };
        let normalized: String = orig.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized != orig {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(normalized),
            })?;
            refined += 1;
        }
    }

    Ok(json!({
        "refinedCount": refined,
        "prompt": prompt,
        "mode": if prompt.is_empty() { "auto" } else { "prompt" },
    }))
}

/// 4. `ai.reorganize`：重新组织（对整图或选中主题的子主题按标题排序或切换结构，可撤销）。
pub(super) fn ai_reorganize(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let target = match topic(session, args, "topic")? {
        Some(k) => k,
        None => {
            let idx = sheet(session, args)?;
            session.doc().sheets()[idx].root
        }
    };
    let strategy = text(args, "strategy").unwrap_or("alphabetical");
    if !["alphabetical", "reverse", "shortestFirst"].contains(&strategy) {
        return Err(CommandError::BadArgs(format!(
            "strategy 仅支持 alphabetical/reverse/shortestFirst，收到 {strategy}"
        )));
    }

    let mut children: Vec<_> = session
        .doc()
        .topic(target)
        .map(|t| t.children().to_vec())
        .unwrap_or_default();
    let original = children.clone();

    children.sort_by(|&a, &b| {
        let ta = session.doc().topic(a).map_or("", |t| t.title_str());
        let tb = session.doc().topic(b).map_or("", |t| t.title_str());
        match strategy {
            "reverse" => tb.cmp(ta),
            "shortestFirst" => ta.chars().count().cmp(&tb.chars().count()).then(ta.cmp(tb)),
            _ => ta.cmp(tb),
        }
    });

    let moved = if children != original {
        for (idx, child) in children.iter().enumerate() {
            session.apply(Op::Move {
                topic: *child,
                parent: target,
                index: idx,
            })?;
        }
        children.len()
    } else {
        0
    };

    if let Some(structure) = text(args, "structure")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        session.apply(Op::SetStructure {
            topic: target,
            structure: Some(structure.to_string()),
        })?;
    }

    Ok(json!({
        "strategy": strategy,
        "reordered": moved,
        "childCount": children.len(),
    }))
}

/// 5. `ai.removeImageBackground`：移除主题图片背景（拒绝无图或公式渲染图，可撤销）。
pub(super) fn ai_remove_image_background(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let target = required_topic(session, args, "topic")?;
    let mut img = object_field(session, Owner::Topic(target), "image")?
        .ok_or_else(|| CommandError::BadArgs("该主题没有可处理的图片".into()))?;
    if img
        .get("isMathJaxImage")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err(CommandError::BadArgs(
            "不支持对数学公式渲染图移除背景".into(),
        ));
    }
    img.insert("backgroundRemoved".into(), json!(true));
    set_field(
        session,
        Owner::Topic(target),
        "image",
        Some(Value::Object(img)),
    )?;
    Ok(json!({
        "backgroundRemoved": true,
    }))
}

/// 6. `ai.thinking`：思考过程面板（查看/复制/加入主题笔记，支持撤销与只读拒绝）。
pub(super) fn ai_thinking(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("toggle");
    let mut state = load_ai_state(session);
    let trace = text(args, "content")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            state
                .get("thinkingTrace")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            "1. 分析当前导图主题结构\n2. 梳理关键分支与依赖\n3. 生成优化建议".to_string()
        });

    state.insert("thinkingTrace".into(), json!(trace));

    match action {
        "toggle" => {
            let cur = state
                .get("thinkingOpen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let enabled = flag(args, "enabled").unwrap_or(!cur);
            state.insert("thinkingOpen".into(), json!(enabled));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "toggle",
                "open": enabled,
                "content": trace,
            }))
        }
        "copy" => {
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "copy",
                "copied": true,
                "content": trace,
            }))
        }
        "addToNote" => {
            let target = required_topic(session, args, "topic")?;
            set_field(
                session,
                Owner::Topic(target),
                "notes",
                Some(json!({ "plain": { "content": trace } })),
            )?;
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "addToNote",
                "addedToNote": true,
                "content": trace,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 toggle/copy/addToNote，收到 {other}"
        ))),
    }
}

/// 7. `ai.mcp`：Xmind MCP 服务器配置（开关、端口与传输模式）。
pub(super) fn ai_mcp(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let mut mcp = state
        .get("mcp")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("enabled".into(), json!(false));
            m.insert("transport".into(), json!("stdio"));
            m.insert("port".into(), json!(38765));
            m
        });

    if let Some(en) = flag(args, "enabled") {
        mcp.insert("enabled".into(), json!(en));
    }
    if let Some(tr) = text(args, "transport") {
        if tr != "stdio" && tr != "sse" && tr != "http" {
            return Err(CommandError::BadArgs(format!(
                "transport 仅支持 stdio/sse/http，收到 {tr}"
            )));
        }
        mcp.insert("transport".into(), json!(tr));
    }
    if let Some(port) = index(args, "port") {
        if !(1024..=65535).contains(&port) {
            return Err(CommandError::BadArgs("port 须在 1024 到 65535 之间".into()));
        }
        mcp.insert("port".into(), json!(port));
    }

    let endpoint = format!(
        "xmind://mcp/{}/{}",
        mcp.get("transport")
            .and_then(Value::as_str)
            .unwrap_or("stdio"),
        mcp.get("port").and_then(Value::as_u64).unwrap_or(38765)
    );
    mcp.insert("endpoint".into(), json!(endpoint));
    state.insert("mcp".into(), Value::Object(mcp.clone()));
    save_ai_state(session, state)?;

    Ok(Value::Object(mcp))
}

/// 8. `ai.cli`：Xmind Skill 与 CLI 工具安装/配置状态。
pub(super) fn ai_cli(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("status");
    let mut state = load_ai_state(session);
    let mut cli = state
        .get("cli")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("installed".into(), json!(false));
            m.insert("binaryPath".into(), json!("/usr/local/bin/xmind"));
            m.insert("skills".into(), json!(["mindmap-edit", "mindmap-export"]));
            m
        });

    match action {
        "status" => Ok(Value::Object(cli)),
        "install" => {
            if let Some(p) = text(args, "binaryPath")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                cli.insert("binaryPath".into(), json!(p));
            }
            cli.insert("installed".into(), json!(true));
            state.insert("cli".into(), Value::Object(cli.clone()));
            save_ai_state(session, state)?;
            Ok(Value::Object(cli))
        }
        "uninstall" => {
            cli.insert("installed".into(), json!(false));
            state.insert("cli".into(), Value::Object(cli.clone()));
            save_ai_state(session, state)?;
            Ok(Value::Object(cli))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 status/install/uninstall，收到 {other}"
        ))),
    }
}

/// 9. `account.signIn`：账号登录（邮箱/手机号/账号/Google/Apple）。
pub(super) fn account_sign_in(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let method = text(args, "method").unwrap_or("email");
    if !SIGN_IN_METHODS.contains(&method) {
        return Err(CommandError::BadArgs(format!(
            "method 仅支持 {}，收到 {method}",
            SIGN_IN_METHODS.join("/")
        )));
    }
    let identifier = text(args, "identifier")
        .or_else(|| text(args, "email"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("登录需要 identifier 或 email 参数".into()))?;
    if method == "email" && !is_valid_email(identifier) {
        return Err(CommandError::BadArgs(
            "email 登录方式要求有效的邮箱地址".into(),
        ));
    }
    let display_name = text(args, "name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(identifier);

    let mut state = load_account_state(session);
    state.insert("signedIn".into(), json!(true));
    state.insert("method".into(), json!(method));
    state.insert("identifier".into(), json!(identifier));
    state.insert("name".into(), json!(display_name));
    state.insert(
        "plan".into(),
        json!(state.get("plan").and_then(Value::as_str).unwrap_or("free")),
    );
    save_account_state(session, state.clone())?;

    Ok(json!({
        "signedIn": true,
        "method": method,
        "identifier": identifier,
        "name": display_name,
    }))
}

/// 10. `account.signOut`：登出当前账号。
pub(super) fn account_sign_out(session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    let mut state = load_account_state(session);
    let was_signed_in = state
        .get("signedIn")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    state.insert("signedIn".into(), json!(false));
    state.remove("method");
    state.remove("identifier");
    save_account_state(session, state)?;

    Ok(json!({
        "signedIn": false,
        "wasSignedIn": was_signed_in,
    }))
}
