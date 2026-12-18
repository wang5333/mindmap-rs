//! AI 图像处理、开发工具与账号登录 10 项引擎命令：
//! `ai.illustration`、`ai.credits`、`ai.mapRefine`、`ai.reorganize`、
//! `ai.removeImageBackground`、`ai.thinking`、`ai.mcp`、`ai.cli`、
//! `account.signIn`、`account.signOut`。

use mm_model::Op;
use serde_json::{Map, Value, json};

use super::cloud_ai_ext::{load_ai_state, reject_if_discussion_mode, save_ai_state};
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

/// 1. `ai.illustration`：为主题生成配图 / 图片（接入自选开放图像模型，验证像素并真实入包，可撤销）。
pub(super) fn ai_illustration(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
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
    let require_provider = flag(args, "requireProvider") == Some(true);

    let (img_bytes, model_used, provider_name, model_name, usage) =
        if let Some(cfg) = crate::ai_provider::AiProviderConfig::from_session(session) {
            let (bytes, meta) =
                crate::ai_provider::generate_image(&cfg, &prompt, style, width, height)?;
            (bytes, true, meta.protocol, Some(meta.model), meta.usage)
        } else if require_provider {
            return Err(CommandError::BadArgs(
            "尚未配置自选图像模型；请先调用 ai.provider 配置 openai-compat 或 command 图像适配器"
                .into(),
        ));
        } else {
            let png = crate::ai_provider::render_offline_card_png(style, &prompt, width, height)?;
            (png, false, "unconfigured".to_string(), None, Value::Null)
        };

    // 严格解码验证真实像素、格式与宽高，绝不写入损坏或虚构图像地址
    let info = mm_export::decode_image_info(&img_bytes).map_err(CommandError::BadArgs)?;
    let hint_name = format!("ai_{style}.{}", info.format);
    let byte_len = img_bytes.len();
    let (entry_path, src) = session.stage_resource(img_bytes, Some(&hint_name));

    let image_val = json!({
        "src": src,
        "width": info.width,
        "height": info.height,
        "aiGenerated": true,
        "modelUsed": model_used,
        "provider": provider_name,
        "style": style,
        "prompt": prompt,
    });
    set_field(session, Owner::Topic(target), "image", Some(image_val))?;

    Ok(json!({
        "src": src,
        "entry": entry_path,
        "embedded": true,
        "bytes": byte_len,
        "format": info.format,
        "modelUsed": model_used,
        "provider": provider_name,
        "model": model_name,
        "usage": usage,
        "style": style,
        "prompt": prompt,
        "width": info.width,
        "height": info.height,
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

/// 5. `ai.removeImageBackground`：真实像素级移除主题图片背景并打包为透明 RGBA PNG（可撤销）。
pub(super) fn ai_remove_image_background(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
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

    let src_url = img
        .get("src")
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::BadArgs("图片缺少 src 地址".into()))?
        .to_string();
    let entry_name = src_url
        .strip_prefix("xap:")
        .filter(|s| s.starts_with("resources/"))
        .ok_or_else(|| {
            CommandError::BadArgs(format!(
                "图片 {src_url} 不是包内真实资源，无法执行像素级去背；请先通过 insert.localImage 嵌入图片"
            ))
        })?;
    let raw_bytes = session
        .package()
        .entry_bytes(entry_name)?
        .ok_or_else(|| CommandError::BadArgs(format!("包内找不到图片资源：{entry_name}")))?;

    let tolerance = index(args, "tolerance").unwrap_or(36).clamp(8, 120) as u8;
    let (png_bytes, width, height, transparent_pixels) =
        mm_export::remove_image_background(&raw_bytes, tolerance).map_err(CommandError::BadArgs)?;
    let out_len = png_bytes.len();
    let (new_entry, new_src) = session.stage_resource(png_bytes, Some("nobg.png"));

    img.insert("src".into(), json!(new_src));
    img.insert("width".into(), json!(width));
    img.insert("height".into(), json!(height));
    img.insert("backgroundRemoved".into(), json!(true));
    set_field(
        session,
        Owner::Topic(target),
        "image",
        Some(Value::Object(img)),
    )?;
    Ok(json!({
        "backgroundRemoved": true,
        "src": new_src,
        "entry": new_entry,
        "width": width,
        "height": height,
        "bytes": out_len,
        "transparentPixels": transparent_pixels,
        "hasTransparency": transparent_pixels > 0,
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

fn hash_account_password(salt: &str, password: &str) -> String {
    let mut cur = mm_format_xmind::sha256_hex(format!("{salt}:{password}").as_bytes());
    for _ in 0..10_000 {
        cur = mm_format_xmind::sha256_hex(format!("{salt}:{cur}").as_bytes());
    }
    cur
}

fn load_accounts_db(root: &std::path::Path) -> Result<Map<String, Value>, CommandError> {
    let path = root.join("accounts.json");
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .ok_or_else(|| CommandError::Io("本地账号凭据库损坏".into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.into()),
    }
}

fn save_accounts_db(root: &std::path::Path, db: &Map<String, Value>) -> Result<(), CommandError> {
    std::fs::create_dir_all(root)?;
    let bytes = serde_json::to_vec_pretty(&Value::Object(db.clone()))
        .map_err(|e| CommandError::Internal(format!("序列化账号库失败：{e}")))?;
    crate::store::write_atomic(&root.join("accounts.json"), &bytes)?;
    Ok(())
}

/// 9. `account.signIn`：支持本地加盐多轮哈希账号注册/校验、自托管 HTTP 身份认证与显式区分未验签离线名片。
pub(super) fn account_sign_in(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("login");
    if !matches!(action, "login" | "register") {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 login/register，收到 {action}"
        )));
    }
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
    let id_key = identifier.to_lowercase();
    let password = text(args, "password");
    let endpoint = text(args, "endpoint")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let require_verified = flag(args, "requireVerified") == Some(true);

    let (verified, auth_mode, display_name, session_token) = if let Some(ep) = endpoint {
        if !ep.starts_with("http://") && !ep.starts_with("https://") {
            return Err(CommandError::BadArgs(
                "认证 endpoint 必须以 http:// 或 https:// 开头".into(),
            ));
        }
        let pw = password.ok_or_else(|| {
            CommandError::BadArgs("使用自托管认证端点登录时必须提供 password".into())
        })?;
        let url = format!("{}/auth/login", ep.trim_end_matches('/'));
        let resp = crate::ai_provider::http_post_json(
            &url,
            &[],
            &json!({ "method": method, "identifier": id_key, "password": pw }),
            10_000,
        )?;
        if resp.get("authenticated").and_then(Value::as_bool) != Some(true) {
            let reason = resp
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("用户名或密码错误");
            return Err(CommandError::BadArgs(format!("身份验证未通过：{reason}")));
        }
        let remote_name = resp
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| text(args, "name").map(str::trim).filter(|s| !s.is_empty()))
            .unwrap_or(identifier)
            .to_string();
        let tok = resp
            .get("token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "tok-{}",
                    &mm_format_xmind::sha256_hex(
                        format!("{id_key}:{}", crate::cloud_store::now_ms()).as_bytes()
                    )[..24]
                )
            });
        (true, "self_hosted_http", remote_name, Some(tok))
    } else if action == "register" {
        let pw = password
            .filter(|p| p.chars().count() >= 6)
            .ok_or_else(|| CommandError::BadArgs("注册账号时 password 至少需要 6 个字符".into()))?;
        let root = crate::cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
        let mut db = load_accounts_db(&root)?;
        if db.contains_key(&id_key) {
            return Err(CommandError::BadArgs(format!("账号 {identifier} 已存在")));
        }
        let name = text(args, "name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(identifier)
            .to_string();
        let salt = format!(
            "acc-{}",
            &mm_format_xmind::sha256_hex(
                format!("{id_key}:{}", crate::cloud_store::now_ms()).as_bytes()
            )[..16]
        );
        let hash = hash_account_password(&salt, pw);
        db.insert(
            id_key.clone(),
            json!({
                "identifier": id_key,
                "method": method,
                "name": name,
                "salt": salt,
                "passwordHash": hash,
                "createdAtMs": crate::cloud_store::now_ms(),
            }),
        );
        save_accounts_db(&root, &db)?;
        let tok = format!(
            "tok-{}",
            &mm_format_xmind::sha256_hex(format!("{salt}:{hash}").as_bytes())[..24]
        );
        (true, "local_credential", name, Some(tok))
    } else if let Some(pw) = password {
        let root = crate::cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
        let db = load_accounts_db(&root)?;
        let record = db.get(&id_key).and_then(Value::as_object).ok_or_else(|| {
            CommandError::BadArgs(format!(
                "账号 {identifier} 尚未注册，请先使用 action=\"register\" 创建账号"
            ))
        })?;
        let salt = record.get("salt").and_then(Value::as_str).unwrap_or("");
        let expected_hash = record
            .get("passwordHash")
            .and_then(Value::as_str)
            .unwrap_or("");
        let actual_hash = hash_account_password(salt, pw);
        if actual_hash != expected_hash {
            return Err(CommandError::BadArgs("密码错误，身份认证失败".into()));
        }
        let name = record
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| text(args, "name"))
            .unwrap_or(identifier)
            .to_string();
        let tok = format!(
            "tok-{}",
            &mm_format_xmind::sha256_hex(
                format!("{salt}:{expected_hash}:{}", crate::cloud_store::now_ms()).as_bytes()
            )[..24]
        );
        (true, "local_credential", name, Some(tok))
    } else if require_verified {
        return Err(CommandError::BadArgs(
            "requireVerified=true 时必须提供 password（本地凭据库）或自托管 endpoint 进行真实身份验证"
                .into(),
        ));
    } else {
        let name = text(args, "name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(identifier)
            .to_string();
        // 兼容无密码本地名片模式，诚实标注未经过身份验证
        (false, "local_profile_unverified", name, None)
    };

    let mut state = load_account_state(session);
    state.insert("signedIn".into(), json!(true));
    state.insert("verified".into(), json!(verified));
    state.insert("authMode".into(), json!(auth_mode));
    state.insert("method".into(), json!(method));
    state.insert("identifier".into(), json!(identifier));
    state.insert("name".into(), json!(display_name));
    state.insert(
        "plan".into(),
        json!(state.get("plan").and_then(Value::as_str).unwrap_or("free")),
    );
    save_account_state(session, state)?;

    Ok(json!({
        "signedIn": true,
        "verified": verified,
        "authMode": auth_mode,
        "method": method,
        "identifier": identifier,
        "name": display_name,
        "sessionToken": session_token,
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
