//! 应用生命周期、授权订阅与窗口显隐命令（Module 11）：
//! `app.upgrade`、`app.subscriptionInfo`、`app.licenseInfo`、`app.enterLicense`、
//! `app.checkForUpdates`、`app.hide`、`app.hideOthers`、`app.showAll`、
//! `app.quitKeepWindows`、`app.closeAllWindows`

use super::{Args, flag, text};
use crate::{CommandError, Session};
use serde_json::{Value, json};

const LICENSE_KEY: &str = "appLicense";
const UPGRADE_KEY: &str = "appUpgradeWindow";
const UPDATE_KEY: &str = "appUpdateState";
const VISIBILITY_KEY: &str = "appVisibility";

const PLANS: &[&str] = &["free", "pro", "proPlus", "team"];
const BILLING_CYCLES: &[&str] = &["monthly", "yearly", "lifetime"];
const UPDATE_CHANNELS: &[&str] = &["stable", "beta"];

fn mask_license(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len());
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().rev().take(4).rev().collect();
    format!("{head}****{tail}")
}

fn current_license(session: &Session) -> Option<&serde_json::Map<String, Value>> {
    session.preference(LICENSE_KEY).and_then(Value::as_object)
}

/// 1. `app.upgrade`：打开或配置升级/购买窗口状态。
pub(super) fn app_upgrade(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let plan = text(args, "plan").unwrap_or("pro");
    if !PLANS.contains(&plan) {
        return Err(CommandError::BadArgs(format!(
            "未知方案 {plan}，可用：{}",
            PLANS.join("、")
        )));
    }
    let billing = text(args, "billing").unwrap_or("yearly");
    if !BILLING_CYCLES.contains(&billing) {
        return Err(CommandError::BadArgs(format!(
            "未知计费周期 {billing}，可用：{}",
            BILLING_CYCLES.join("、")
        )));
    }
    let open = flag(args, "enabled").unwrap_or(true);
    let state = json!({
        "open": open,
        "selectedPlan": plan,
        "billing": billing,
        "availablePlans": PLANS,
        "allFeaturesFreeLocally": true,
    });
    session.set_preference(UPGRADE_KEY, state.clone())?;
    Ok(state)
}

/// 2. `app.subscriptionInfo`：查询当前订阅方案与权益信息。
pub(super) fn app_subscription_info(
    session: &mut Session,
    _args: &Args,
) -> Result<Value, CommandError> {
    let license = current_license(session);
    let plan = license
        .and_then(|m| m.get("plan").and_then(Value::as_str))
        .unwrap_or("free");
    let active = license
        .and_then(|m| m.get("active").and_then(Value::as_bool))
        .unwrap_or(false);
    let billing = session
        .preference(UPGRADE_KEY)
        .and_then(|v| v.get("billing").and_then(Value::as_str))
        .unwrap_or("lifetime");
    Ok(json!({
        "plan": plan,
        "status": if active { "active" } else { "free" },
        "billing": billing,
        "localAllUnlocked": true,
        "seats": 1,
    }))
}

/// 3. `app.licenseInfo`：查询当前授权序列号、验签状态与开源免费声明。
pub(super) fn app_license_info(session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    let license = current_license(session);
    let active = license
        .and_then(|m| m.get("active").and_then(Value::as_bool))
        .unwrap_or(false);
    let plan = license
        .and_then(|m| m.get("plan").and_then(Value::as_str))
        .unwrap_or("free");
    let masked = license
        .and_then(|m| m.get("maskedKey").and_then(Value::as_str))
        .map(str::to_string);
    let holder = license
        .and_then(|m| m.get("holder").and_then(Value::as_str))
        .map(str::to_string);
    let verified = license
        .and_then(|m| m.get("verified").and_then(Value::as_bool))
        .unwrap_or(false);
    let verification_mode = license
        .and_then(|m| m.get("verificationMode").and_then(Value::as_str))
        .unwrap_or("none");
    Ok(json!({
        "activated": active,
        "verified": verified,
        "verificationMode": verification_mode,
        "openSourceFree": true,
        "plan": plan,
        "maskedKey": masked,
        "holder": holder,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
    }))
}

fn license_plan_code(plan: &str) -> Option<&'static str> {
    match plan {
        "pro" => Some("PRO"),
        "proPlus" => Some("PROPLUS"),
        "team" => Some("TEAM"),
        _ => None,
    }
}

/// 校验独立开源 HMAC-SHA256 签名授权码：`MM-<PLAN_CODE>-<SERIAL>-<16位大写HMAC>`。
fn verify_signed_license_key(
    raw_key: &str,
    expected_plan: &str,
    secret: &str,
) -> Result<(), CommandError> {
    let parts: Vec<&str> = raw_key.split('-').collect();
    if parts.len() != 4 || parts[0] != "MM" {
        return Err(CommandError::BadArgs(
            "签名序列号格式必须为 MM-<PLAN>-<SERIAL>-<16位HMAC>".into(),
        ));
    }
    let Some(expected_code) = license_plan_code(expected_plan) else {
        return Err(CommandError::BadArgs(format!(
            "不支持的授权方案：{expected_plan}"
        )));
    };
    if !parts[1].eq_ignore_ascii_case(expected_code) {
        return Err(CommandError::BadArgs(format!(
            "序列号方案代码 ({}) 与目标方案 ({expected_plan}) 不匹配",
            parts[1]
        )));
    }
    if parts[2].len() < 4 || !parts[2].chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(CommandError::BadArgs("序列号主体编号无效".into()));
    }
    let payload = format!("MM-{}-{}", expected_code, parts[2].to_ascii_uppercase());
    let full_hmac = mm_format_xmind::hmac_sha256_hex(secret.as_bytes(), payload.as_bytes());
    let expected_tag = full_hmac[..16].to_ascii_uppercase();
    if !parts[3].eq_ignore_ascii_case(&expected_tag) {
        return Err(CommandError::BadArgs(
            "授权序列号密码学签名校验失败（序列号已被篡改或密钥不匹配）".into(),
        ));
    }
    Ok(())
}

/// 4. `app.enterLicense`：输入或移除授权序列号（支持独立 HMAC-SHA256 离线验签与自托管 HTTP 验签端点）。
pub(super) fn app_enter_license(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "remove") == Some(true) {
        let cleared = json!({
            "active": false,
            "verified": false,
            "verificationMode": "none",
            "openSourceFree": true,
            "plan": "free",
            "maskedKey": Value::Null,
            "holder": Value::Null,
        });
        session.set_preference(LICENSE_KEY, cleared.clone())?;
        return Ok(cleared);
    }

    let raw_key = text(args, "key")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少有效的序列号 key".into()))?;
    if raw_key.chars().count() < 8
        || !raw_key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(CommandError::BadArgs(
            "序列号格式无效：须至少 8 位且仅含字母、数字或连字符".into(),
        ));
    }
    let plan = text(args, "plan").unwrap_or("pro");
    if !PLANS.contains(&plan) || plan == "free" {
        return Err(CommandError::BadArgs(format!(
            "授权方案仅支持 pro/proPlus/team，收到 {plan}"
        )));
    }
    let holder = text(args, "holder")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let require_verified = flag(args, "requireVerified") == Some(true);
    let endpoint = text(args, "endpoint")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (verified, verification_mode) = if let Some(ep) = endpoint {
        if !ep.starts_with("http://") && !ep.starts_with("https://") {
            return Err(CommandError::BadArgs(
                "验签 endpoint 必须以 http:// 或 https:// 开头".into(),
            ));
        }
        let url = format!("{}/license/verify", ep.trim_end_matches('/'));
        let resp = crate::ai_provider::http_post_json(
            &url,
            &[],
            &json!({ "key": raw_key, "plan": plan, "holder": holder }),
            10_000,
        )?;
        if resp.get("valid").and_then(Value::as_bool) != Some(true) {
            let reason = resp
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("授权服务端拒绝该序列号");
            return Err(CommandError::BadArgs(format!(
                "在线授权校验未通过：{reason}"
            )));
        }
        (true, "self_hosted_http")
    } else if raw_key.starts_with("MM-") || require_verified {
        let secret = text(args, "secretEnv")
            .and_then(|env_name| std::env::var(env_name).ok())
            .or_else(|| std::env::var("MINDMAP_LICENSE_SECRET").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "mindmap-rs-open-license-v1".to_string());
        verify_signed_license_key(raw_key, plan, &secret)?;
        (true, "hmac-sha256")
    } else {
        // 兼容非签名旧格式序列号，但诚实标注未经过密码学/服务端验签
        (false, "unverified_legacy_key")
    };

    let state = json!({
        "active": true,
        "verified": verified,
        "verificationMode": verification_mode,
        "openSourceFree": true,
        "plan": plan,
        "maskedKey": mask_license(raw_key),
        "holder": holder,
    });
    session.set_preference(LICENSE_KEY, state.clone())?;
    Ok(state)
}

fn parse_semver(ver: &str) -> Option<(u64, u64, u64)> {
    let clean = ver.trim().trim_start_matches('v');
    let core = clean.split('-').next().unwrap_or(clean);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// 5. `app.checkForUpdates`：真实读取更新清单（HTTP/HTTPS URL 或本地 JSON）进行 SemVer 比较并汇报失败状态。
pub(super) fn app_check_for_updates(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let channel = text(args, "channel").unwrap_or("stable");
    if !UPDATE_CHANNELS.contains(&channel) {
        return Err(CommandError::BadArgs(format!(
            "channel 仅支持 stable 或 beta，收到 {channel}"
        )));
    }
    let auto_update = session
        .preference("autoUpdate")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let current = env!("CARGO_PKG_VERSION");

    let manifest_url = text(args, "manifestUrl")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let manifest_path = text(args, "manifestPath")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (latest, update_available, source, checked_remote, release_notes, download_url) =
        if let Some(url) = manifest_url {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(CommandError::BadArgs(
                    "manifestUrl 必须以 http:// 或 https:// 开头".into(),
                ));
            }
            let resp = crate::ai_provider::http_post_json(
                url,
                &[],
                &json!({ "channel": channel, "currentVersion": current }),
                10_000,
            )?;
            let channel_obj = resp.get(channel).and_then(Value::as_object);
            let latest_ver = channel_obj
                .and_then(|o| o.get("version"))
                .or_else(|| resp.get("latestVersion"))
                .or_else(|| resp.get("version"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("更新清单响应缺少有效版本号".into()))?
                .to_string();
            let notes = channel_obj
                .and_then(|o| o.get("notes"))
                .or_else(|| resp.get("releaseNotes"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let dl = channel_obj
                .and_then(|o| o.get("downloadUrl"))
                .or_else(|| resp.get("downloadUrl"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let newer = match (parse_semver(current), parse_semver(&latest_ver)) {
                (Some(c), Some(l)) => l > c,
                _ => latest_ver != current,
            };
            (latest_ver, newer, "remote_manifest", true, notes, dl)
        } else if let Some(path_str) = manifest_path {
            let raw = std::fs::read(path_str).map_err(|e| {
                CommandError::BadArgs(format!("读取更新清单失败（{path_str}）：{e}"))
            })?;
            let resp: Value = serde_json::from_slice(&raw)
                .map_err(|e| CommandError::BadArgs(format!("更新清单 JSON 解析失败：{e}")))?;
            let channel_obj = resp.get(channel).and_then(Value::as_object);
            let latest_ver = channel_obj
                .and_then(|o| o.get("version"))
                .or_else(|| resp.get("latestVersion"))
                .or_else(|| resp.get("version"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("更新清单缺少有效版本号".into()))?
                .to_string();
            let notes = channel_obj
                .and_then(|o| o.get("notes"))
                .or_else(|| resp.get("releaseNotes"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let dl = channel_obj
                .and_then(|o| o.get("downloadUrl"))
                .or_else(|| resp.get("downloadUrl"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let newer = match (parse_semver(current), parse_semver(&latest_ver)) {
                (Some(c), Some(l)) => l > c,
                _ => latest_ver != current,
            };
            (latest_ver, newer, "local_manifest", true, notes, dl)
        } else {
            (
                current.to_string(),
                false,
                "offline_local",
                false,
                None,
                None,
            )
        };

    let state = json!({
        "currentVersion": current,
        "latestVersion": latest,
        "updateAvailable": update_available,
        "channel": channel,
        "autoUpdate": auto_update,
        "checked": true,
        "checkedRemote": checked_remote,
        "source": source,
        "releaseNotes": release_notes,
        "downloadUrl": download_url,
    });
    session.set_preference(UPDATE_KEY, state.clone())?;
    Ok(state)
}

fn read_visibility(session: &Session) -> (bool, bool) {
    let obj = session
        .preference(VISIBILITY_KEY)
        .and_then(Value::as_object);
    let hidden = obj
        .and_then(|m| m.get("hidden").and_then(Value::as_bool))
        .unwrap_or(false);
    let others_hidden = obj
        .and_then(|m| m.get("othersHidden").and_then(Value::as_bool))
        .unwrap_or(false);
    (hidden, others_hidden)
}

/// 6. `app.hide`：隐藏应用窗口。
pub(super) fn app_hide(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (_, others_hidden) = read_visibility(session);
    let hidden = flag(args, "enabled").unwrap_or(true);
    let state = json!({
        "hidden": hidden,
        "othersHidden": others_hidden,
    });
    session.set_preference(VISIBILITY_KEY, state.clone())?;
    Ok(state)
}

/// 7. `app.hideOthers`：隐藏其他应用窗口。
pub(super) fn app_hide_others(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (hidden, _) = read_visibility(session);
    let others_hidden = flag(args, "enabled").unwrap_or(true);
    let state = json!({
        "hidden": hidden,
        "othersHidden": others_hidden,
    });
    session.set_preference(VISIBILITY_KEY, state.clone())?;
    Ok(state)
}

/// 8. `app.showAll`：显示全部窗口并取消隐藏/最小化状态。
pub(super) fn app_show_all(session: &mut Session, _args: &Args) -> Result<Value, CommandError> {
    session.sync_minimized(false);
    let state = json!({
        "hidden": false,
        "othersHidden": false,
        "minimized": false,
        "tabs": session.tabs().count(),
    });
    session.set_preference(
        VISIBILITY_KEY,
        json!({ "hidden": false, "othersHidden": false }),
    )?;
    Ok(state)
}

/// 9. `app.quitKeepWindows`：退出并保留当前打开窗口状态（下次启动恢复）。
pub(super) fn app_quit_keep_windows(
    session: &mut Session,
    _args: &Args,
) -> Result<Value, CommandError> {
    let open_tabs = session.tabs().count();
    let needs_confirmation = session.tabs().any(Session::is_dirty);
    session.set_preference("restoreWindowsOnLaunch", json!(true))?;
    Ok(json!({
        "keepWindows": true,
        "openTabs": open_tabs,
        "needsConfirmation": needs_confirmation,
        "quitRequested": false,
    }))
}

/// 10. `app.closeAllWindows`：关闭所有打开的窗口/标签页（存在未保存修改时须确认）。
pub(super) fn app_close_all_windows(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let discard = flag(args, "discardChanges") == Some(true);
    let dirty_tabs = session.tabs().filter(|t| t.is_dirty()).count();
    if dirty_tabs > 0 && !discard {
        return Ok(json!({
            "closed": false,
            "needsConfirmation": true,
            "dirtyTabs": dirty_tabs,
            "tabs": session.tabs().count(),
        }));
    }
    let total_before = session.tabs().count();
    while session.confirm_close_tab() {}
    session.replace_with(Session::blank());
    Ok(json!({
        "closed": true,
        "closedCount": total_before,
        "needsConfirmation": false,
        "tabs": session.tabs().count(),
    }))
}
