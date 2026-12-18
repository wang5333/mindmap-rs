//! 文件管理与安全扩展引擎命令（Module 1）：
//! - 新建：`file.newFromTemplate`、`file.newFromLibrary`
//! - 存储与缓存：`file.saveLocation`、`file.fileCache`、`file.versionHistory`
//! - 安全与修复：`file.setPassword`、`file.openEncrypted`、`file.repairOpen`
//! - 关闭与附件：`file.closeFile`、`file.openAttachment`

use super::fields::{Owner, extension, set_extension, unknown_shape};
use super::{Args, doc_stats, flag, id_of, required_topic, resources, text, write_export};
use crate::{Access, CommandError, Session};
use mm_model::{Op, Slot, Topic};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const PASSWORD_PROVIDER: &str = "org.xmind.ui.password";

#[derive(Clone, Debug)]
pub(crate) struct CacheEntry {
    pub id: String,
    pub title: String,
    pub created_ms: u64,
    pub bytes: Vec<u8>,
    pub topics: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct VersionEntry {
    pub id: String,
    pub label: String,
    pub revision: u64,
    pub created_ms: u64,
    pub topics: usize,
    pub bytes: Vec<u8>,
}

struct TemplateSpec {
    id: &'static str,
    title: &'static str,
    category: &'static str,
    structure: &'static str,
    root: &'static str,
    branches: &'static [(&'static str, &'static [&'static str])],
}

const TEMPLATES: &[TemplateSpec] = &[
    TemplateSpec {
        id: "blank",
        title: "空白导图",
        category: "基础",
        structure: "org.xmind.ui.map.clockwise",
        root: "中心主题",
        branches: &[("分支主题 1", &[]), ("分支主题 2", &[])],
    },
    TemplateSpec {
        id: "project-plan",
        title: "项目计划",
        category: "项目管理",
        structure: "org.xmind.ui.logic.right",
        root: "项目计划",
        branches: &[
            ("目标与范围", &["核心目标", "交付物", "非目标"]),
            ("里程碑", &["阶段一：设计", "阶段二：实现", "阶段三：验收"]),
            ("风险与应对", &["进度风险", "资源风险"]),
        ],
    },
    TemplateSpec {
        id: "meeting-notes",
        title: "会议纪要",
        category: "效率",
        structure: "org.xmind.ui.tree.right",
        root: "会议纪要",
        branches: &[
            ("参会与议题", &["时间地点", "核心议题"]),
            ("讨论结论", &["已确认事项", "待定事项"]),
            ("行动项", &["负责人与截止日期"]),
        ],
    },
    TemplateSpec {
        id: "swot",
        title: "SWOT 分析",
        category: "分析",
        structure: "org.xmind.ui.map.clockwise",
        root: "SWOT 分析",
        branches: &[
            ("优势 Strengths", &["核心竞争力"]),
            ("劣势 Weaknesses", &["待改进项"]),
            ("机会 Opportunities", &["外部趋势"]),
            ("威胁 Threats", &["潜在挑战"]),
        ],
    },
    TemplateSpec {
        id: "weekly-plan",
        title: "周计划",
        category: "计划",
        structure: "org.xmind.ui.timeline.horizontal",
        root: "本周计划",
        branches: &[
            ("周一至周二", &["重点任务 1"]),
            ("周三至周四", &["重点任务 2"]),
            ("周五复盘", &["总结与下周准备"]),
        ],
    },
    TemplateSpec {
        id: "reading-notes",
        title: "读书笔记",
        category: "学习",
        structure: "org.xmind.ui.brace.right",
        root: "读书笔记",
        branches: &[
            ("书籍信息", &["作者与背景", "阅读目的"]),
            ("核心观点", &["章节要点", "金句摘录"]),
            ("个人思考", &["实践启发"]),
        ],
    },
    TemplateSpec {
        id: "okr",
        title: "OKR 目标拆解",
        category: "管理",
        structure: "org.xmind.ui.org-chart.down",
        root: "季度 OKR",
        branches: &[
            ("目标 O1", &["KR1 关键结果", "KR2 关键结果"]),
            ("目标 O2", &["KR1 关键结果", "KR2 关键结果"]),
        ],
    },
    TemplateSpec {
        id: "product-roadmap",
        title: "产品路线图",
        category: "产品",
        structure: "org.xmind.ui.timeline.vertical",
        root: "产品路线图",
        branches: &[
            ("Q1 基础能力", &["核心架构", "MVP 上线"]),
            ("Q2 体验优化", &["性能提升", "生态集成"]),
            ("Q3 规模增长", &["企业版特性"]),
        ],
    },
    TemplateSpec {
        id: "brainstorm",
        title: "头脑风暴",
        category: "创意",
        structure: "org.xmind.ui.map.unbalanced",
        root: "创意主题",
        branches: &[
            ("方向 A", &["想法 1", "想法 2"]),
            ("方向 B", &["想法 3", "想法 4"]),
            ("筛选标准", &["可行性", "影响力"]),
        ],
    },
];

const LIBRARY_MAPS: &[TemplateSpec] = &[
    TemplateSpec {
        id: "decision-tree",
        title: "决策评估树",
        category: "决策",
        structure: "org.xmind.ui.logic.right",
        root: "关键决策",
        branches: &[
            ("方案 A", &["收益", "成本", "风险"]),
            ("方案 B", &["收益", "成本", "风险"]),
            ("最终选择", &["判定依据"]),
        ],
    },
    TemplateSpec {
        id: "study-roadmap",
        title: "技能学习路径",
        category: "学习",
        structure: "org.xmind.ui.tree.right",
        root: "学习路线",
        branches: &[
            ("入门基础", &["概念梳理", "环境搭建"]),
            ("实战练习", &["小型项目", "代码复盘"]),
            ("进阶精通", &["底层原理", "开源贡献"]),
        ],
    },
    TemplateSpec {
        id: "sprint-retro",
        title: "迭代复盘",
        category: "研发",
        structure: "org.xmind.ui.fishbone.leftHeaded",
        root: "迭代复盘",
        branches: &[
            ("做得好", &["协作顺畅", "质量稳定"]),
            ("待改进", &["需求变更", "测试覆盖"]),
            ("改进行动", &["下迭代落地项"]),
        ],
    },
    TemplateSpec {
        id: "launch-checklist",
        title: "发布检查清单",
        category: "运维",
        structure: "org.xmind.ui.logic.right",
        root: "上线检查",
        branches: &[
            ("发布前", &["回归测试", "备份方案", "监控告警"]),
            ("发布中", &["灰度验证", "核心指标观察"]),
            ("发布后", &["用户反馈", "复盘归档"]),
        ],
    },
    TemplateSpec {
        id: "knowledge-base",
        title: "个人知识库",
        category: "知识管理",
        structure: "org.xmind.ui.map.clockwise",
        root: "知识体系",
        branches: &[
            ("输入收集", &["文章", "课程", "灵感"]),
            ("整理归档", &["领域主题", "标签索引"]),
            ("输出应用", &["写作", "分享"]),
        ],
    },
];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn build_session_from_spec(
    spec: &TemplateSpec,
    custom_title: Option<&str>,
) -> Result<Session, CommandError> {
    let mut s = Session::blank();
    let root = s.doc().sheets()[0].root;
    let sheet_title = custom_title.unwrap_or(spec.title).to_string();
    let root_title = custom_title.unwrap_or(spec.root).to_string();

    s.doc.apply(Op::SetSheetTitle {
        sheet: 0,
        title: Some(sheet_title),
    })?;
    s.doc.apply(Op::SetTitle {
        topic: root,
        title: Some(root_title),
    })?;
    s.doc.apply(Op::SetStructure {
        topic: root,
        structure: Some(spec.structure.to_string()),
    })?;

    for (b_idx, (branch_title, leaves)) in spec.branches.iter().enumerate() {
        let (b_key, _) = s.new_topic((*branch_title).to_string())?;
        s.doc.apply(Op::Attach {
            topic: b_key,
            parent: root,
            index: b_idx,
        })?;
        for (l_idx, leaf_title) in leaves.iter().enumerate() {
            let (l_key, _) = s.new_topic((*leaf_title).to_string())?;
            s.doc.apply(Op::Attach {
                topic: l_key,
                parent: b_key,
                index: l_idx,
            })?;
        }
    }
    Ok(s)
}

pub(crate) fn template_catalog() -> Vec<Value> {
    TEMPLATES
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "category": t.category,
                "structure": t.structure,
                "branches": t.branches.len(),
            })
        })
        .collect()
}

pub(crate) fn library_catalog() -> Vec<Value> {
    LIBRARY_MAPS
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "category": t.category,
                "structure": t.structure,
                "branches": t.branches.len(),
            })
        })
        .collect()
}

/// 1. `file.newFromTemplate`：从内置模板新建导图，或列出可用模板。
pub(super) fn new_from_template(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "list") == Some(true) {
        return Ok(json!({ "templates": template_catalog() }));
    }
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let tid = text(args, "template").unwrap_or("blank");
    let spec = TEMPLATES.iter().find(|t| t.id == tid).ok_or_else(|| {
        let ids: Vec<&str> = TEMPLATES.iter().map(|t| t.id).collect();
        CommandError::BadArgs(format!("未知模板 {tid}，可用：{}", ids.join("、")))
    })?;
    let next = build_session_from_spec(spec, text(args, "title"))?;
    session.replace_with(next);
    let mut stats = doc_stats(session, &Args::new())?;
    if let Some(obj) = stats.as_object_mut() {
        obj.insert("template".into(), json!(spec.id));
    }
    Ok(stats)
}

/// 2. `file.newFromLibrary`：从内置图库新建导图，或列出图库条目。
pub(super) fn new_from_library(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if flag(args, "list") == Some(true) {
        return Ok(json!({ "items": library_catalog() }));
    }
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let item_id = text(args, "item").unwrap_or("decision-tree");
    let spec = LIBRARY_MAPS
        .iter()
        .find(|t| t.id == item_id)
        .ok_or_else(|| {
            let ids: Vec<&str> = LIBRARY_MAPS.iter().map(|t| t.id).collect();
            CommandError::BadArgs(format!("未知图库项 {item_id}，可用：{}", ids.join("、")))
        })?;
    let next = build_session_from_spec(spec, text(args, "title"))?;
    session.replace_with(next);
    let mut stats = doc_stats(session, &Args::new())?;
    if let Some(obj) = stats.as_object_mut() {
        obj.insert("item".into(), json!(spec.id));
    }
    Ok(stats)
}

/// 3. `file.saveLocation`：查询或设置保存位置（本机 local / 云端 cloud）及默认本地目录。
pub(super) fn save_location(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if let Some(loc) = text(args, "location") {
        if !matches!(loc, "local" | "cloud") {
            return Err(CommandError::BadArgs(
                "location 仅支持 local 或 cloud".into(),
            ));
        }
        session.set_preference("saveLocation", json!(loc))?;
    }
    if let Some(dir) = text(args, "directory") {
        let trimmed = dir.trim();
        if trimmed.is_empty() {
            session.set_preference("saveDirectory", Value::Null)?;
        } else {
            session.set_preference("saveDirectory", json!(trimmed))?;
        }
    }
    let current = session
        .preference("saveLocation")
        .and_then(Value::as_str)
        .filter(|v| matches!(*v, "local" | "cloud"))
        .unwrap_or("local");
    let directory = session
        .preference("saveDirectory")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(json!({
        "location": current,
        "directory": directory,
        "path": session.path().map(|p| p.display().to_string()),
        "cloudAvailable": false,
    }))
}

/// 4. `file.fileCache`：文件缓存（自动备份列表、创建快照、取回、清空）。
pub(super) fn file_cache(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    match action {
        "list" => {
            let items: Vec<Value> = session
                .file_cache
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "title": c.title,
                        "created": c.created_ms,
                        "bytes": c.bytes.len(),
                        "topics": c.topics,
                    })
                })
                .collect();
            Ok(json!({ "action": "list", "count": items.len(), "items": items }))
        }
        "snapshot" => {
            let bytes = session.package().write(session.doc())?;
            let id = format!("cache-{}", session.file_cache.len() + 1);
            let title = text(args, "title")
                .map(str::to_string)
                .or_else(|| session.doc().sheets().first().and_then(|s| s.title.clone()))
                .unwrap_or_else(|| "未命名导图".into());
            let entry = CacheEntry {
                id: id.clone(),
                title: title.clone(),
                created_ms: now_ms(),
                topics: session.doc().live_count(),
                bytes,
            };
            let size = entry.bytes.len();
            session.file_cache.push(entry);
            Ok(json!({
                "action": "snapshot",
                "id": id,
                "title": title,
                "bytes": size,
                "count": session.file_cache.len(),
            }))
        }
        "restore" => {
            if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
                return Err(CommandError::Unsaved);
            }
            let target_id = text(args, "id")
                .ok_or_else(|| CommandError::BadArgs("action=restore 时必须提供 id".into()))?;
            let bytes = session
                .file_cache
                .iter()
                .find(|c| c.id == target_id)
                .map(|c| c.bytes.clone())
                .ok_or_else(|| CommandError::BadArgs(format!("找不到缓存条目 {target_id}")))?;
            let restored = Session::from_bytes(bytes)?;
            let history = session.version_history.clone();
            session.replace_with(restored);
            session.version_history = history;
            Ok(json!({
                "action": "restore",
                "id": target_id,
                "topics": session.doc().live_count(),
                "sheets": session.doc().sheets().len(),
            }))
        }
        "clear" => {
            let cleared = session.file_cache.len();
            session.file_cache.clear();
            Ok(json!({ "action": "clear", "cleared": cleared }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/snapshot/restore/clear，收到 {other}"
        ))),
    }
}

/// 纯 Rust 盐值摘要（无外部依赖，非明文存储，供本地口令校验）。
fn hash_password(salt: &str, password: &str) -> String {
    let mut state: [u64; 4] = [
        0xcbf2_9ce4_8422_2325,
        0x8422_2325_cbf2_9ce4,
        0x9e37_79b9_7f4a_7c15,
        0xbf58_476d_1ce4_e5b9,
    ];
    for round in 0u64..128 {
        for &byte in salt
            .as_bytes()
            .iter()
            .chain(b":")
            .chain(password.as_bytes())
        {
            let v = u64::from(byte).wrapping_add(round.wrapping_mul(31));
            state[0] = (state[0] ^ v).wrapping_mul(0x0000_0100_0000_01b3);
            state[1] = state[1].rotate_left(13) ^ state[0].wrapping_mul(0x94d0_49bb_1331_11eb);
            state[2] = state[2].rotate_left(29).wrapping_add(state[1] ^ v);
            state[3] = (state[3] ^ state[2]).rotate_left(17).wrapping_add(round);
        }
    }
    format!(
        "{:016x}{:016x}{:016x}{:016x}",
        state[0], state[1], state[2], state[3]
    )
}

fn read_password_meta(session: &Session) -> Result<Option<Map<String, Value>>, CommandError> {
    if session.doc().sheets().is_empty() {
        return Ok(None);
    }
    match extension(session, Owner::Sheet(0), PASSWORD_PROVIDER)? {
        None => Ok(None),
        Some((_, Value::Object(map))) => Ok(Some(map)),
        Some(_) => Err(unknown_shape(PASSWORD_PROVIDER)),
    }
}

fn verify_password_meta(meta: &Map<String, Value>, password: &str) -> bool {
    let Some(salt) = meta.get("salt").and_then(Value::as_str) else {
        return false;
    };
    let Some(expected) = meta.get("digest").and_then(Value::as_str) else {
        return false;
    };
    hash_password(salt, password) == expected
}

/// 5. `file.setPassword`：设置、修改或移除文件密码与密码提示（可撤销、只读文件拒绝）。
pub(super) fn set_password(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.doc().sheets().is_empty() {
        return Err(CommandError::BadArgs("当前文档没有画布".into()));
    }
    let remove = flag(args, "remove") == Some(true);
    let new_pw = text(args, "password");
    let current_pw = text(args, "currentPassword");
    let hint = text(args, "hint");

    let existing = read_password_meta(session)?;
    let has_existing_password = existing.is_some()
        || (session.package().is_encrypted() && session.active_encryption().is_some());
    if has_existing_password {
        let supplied = current_pw.ok_or_else(|| {
            CommandError::BadArgs("文件已设置密码，请提供 currentPassword".into())
        })?;
        let ok_meta = existing
            .as_ref()
            .is_some_and(|meta| verify_password_meta(meta, supplied));
        let ok_mem = session
            .encryption_password()
            .is_some_and(|pw| pw == supplied);
        if !ok_meta && !ok_mem {
            return Err(CommandError::BadArgs("当前密码不正确".into()));
        }
    }

    if remove {
        let changed = set_extension(session, Owner::Sheet(0), PASSWORD_PROVIDER, None)?;
        session.mark_encryption_removed(true);
        return Ok(json!({
            "protected": false,
            "removed": true,
            "changed": changed,
            "hint": Value::Null,
        }));
    }

    let pw = new_pw.ok_or_else(|| CommandError::BadArgs("设置密码时必须提供 password".into()))?;
    if pw.is_empty() {
        return Err(CommandError::BadArgs(
            "密码不能为空，移除请传 remove: true".into(),
        ));
    }
    let salt = session.fresh_id();
    let digest = hash_password(&salt, pw);
    let mut map = Map::new();
    map.insert("algorithm".into(), json!("AES/CBC/PKCS5Padding"));
    map.insert("keyDerivation".into(), json!("PBKDF2WithHmacSHA512"));
    map.insert("salt".into(), json!(salt));
    map.insert("digest".into(), json!(digest));
    let hint_opt = hint.filter(|s| !s.is_empty()).map(str::to_string);
    if let Some(ref h) = hint_opt {
        map.insert("hint".into(), json!(h));
    }

    let changed = set_extension(
        session,
        Owner::Sheet(0),
        PASSWORD_PROVIDER,
        Some(Value::Object(map.clone())),
    )?;
    session.set_encryption_credentials(Some(pw.to_string()), hint_opt);
    Ok(json!({
        "protected": true,
        "encryptedOnSave": true,
        "algorithm": "AES/CBC/PKCS5Padding",
        "keyDerivation": "PBKDF2WithHmacSHA512",
        "changed": changed,
        "hint": map.get("hint").cloned().unwrap_or(Value::Null),
    }))
}

/// 6. `file.openEncrypted`：打开加密/密码保护的文件，支持读取密码提示与真实 AES-CBC/PBKDF2 解密。
pub(super) fn open_encrypted(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    let hint_only = flag(args, "hintOnly") == Some(true);
    if !hint_only && session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }

    let candidate = Session::open(path)?;
    // 情况 1：真实加密包（manifest.json 含 encryption-data，兼容原版 Xmind 27.01）
    if candidate.package().is_encrypted() {
        let hint = candidate
            .package()
            .password_hint()
            .map(|h| Value::String(h.to_string()))
            .unwrap_or(Value::Null);
        if hint_only {
            return Ok(json!({
                "path": path_str,
                "encrypted": true,
                "unlocked": false,
                "hint": hint,
            }));
        }
        let pw = text(args, "password")
            .ok_or_else(|| CommandError::BadArgs("文件已加密保护，请提供 password".into()))?;
        let decrypted = Session::open_with_password(path, pw).map_err(|e| match e {
            CommandError::Format(mm_format_xmind::FormatError::Crypto(_)) => {
                CommandError::BadArgs("密码错误或密文已损坏，无法打开加密文件".into())
            }
            other => other,
        })?;
        session.replace_with(decrypted);
        session.remember_recent(path);
        return Ok(json!({
            "path": path_str,
            "encrypted": true,
            "unlocked": true,
            "hint": hint,
            "topics": session.doc().live_count(),
            "sheets": session.doc().sheets().len(),
        }));
    }

    // 情况 2：其他无法解密的只读损坏包
    if let Access::ReadOnly(reason) = candidate.access() {
        if hint_only {
            return Ok(json!({
                "path": path_str,
                "encrypted": false,
                "unlocked": false,
                "hint": Value::Null,
                "reason": reason,
            }));
        }
        return Err(CommandError::BadArgs(format!(
            "文件无法作为加密导图打开：{reason}"
        )));
    }

    // 情况 2：带有 org.xmind.ui.password 保护元数据
    let meta = read_password_meta(&candidate)?;
    if let Some(meta) = meta {
        let hint = meta.get("hint").cloned().unwrap_or(Value::Null);
        if hint_only {
            return Ok(json!({
                "path": path_str,
                "encrypted": true,
                "unlocked": false,
                "hint": hint,
            }));
        }
        let pw = text(args, "password")
            .ok_or_else(|| CommandError::BadArgs("文件已设密码，请提供 password".into()))?;
        if !verify_password_meta(&meta, pw) {
            return Err(CommandError::BadArgs("密码错误，无法打开加密文件".into()));
        }
        session.replace_with(candidate);
        session.remember_recent(path);
        return Ok(json!({
            "path": path_str,
            "encrypted": true,
            "unlocked": true,
            "hint": hint,
            "topics": session.doc().live_count(),
            "sheets": session.doc().sheets().len(),
        }));
    }

    // 普通未加密文件也可直接打开并返回 encrypted=false
    if hint_only {
        return Ok(json!({
            "path": path_str,
            "encrypted": false,
            "unlocked": true,
            "hint": Value::Null,
        }));
    }
    session.replace_with(candidate);
    session.remember_recent(path);
    Ok(json!({
        "path": path_str,
        "encrypted": false,
        "unlocked": true,
        "hint": Value::Null,
        "topics": session.doc().live_count(),
        "sheets": session.doc().sheets().len(),
    }))
}

/// 7. `file.versionHistory`：查看、创建或恢复文档版本历史快照。
pub(super) fn version_history(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    match action {
        "list" => {
            let versions: Vec<Value> = session
                .version_history
                .iter()
                .map(|v| {
                    json!({
                        "id": v.id,
                        "label": v.label,
                        "revision": v.revision,
                        "created": v.created_ms,
                        "topics": v.topics,
                        "bytes": v.bytes.len(),
                    })
                })
                .collect();
            Ok(json!({
                "action": "list",
                "count": versions.len(),
                "versions": versions,
                "cloudSynced": false,
            }))
        }
        "create" => {
            let bytes = session.package().write(session.doc())?;
            let idx = session.version_history.len() + 1;
            let id = format!("v{idx}");
            let label = text(args, "label")
                .map(str::to_string)
                .unwrap_or_else(|| format!("版本 {idx}"));
            let entry = VersionEntry {
                id: id.clone(),
                label: label.clone(),
                revision: session.doc().revision(),
                created_ms: now_ms(),
                topics: session.doc().live_count(),
                bytes,
            };
            let size = entry.bytes.len();
            session.version_history.push(entry);
            Ok(json!({
                "action": "create",
                "id": id,
                "label": label,
                "bytes": size,
                "count": session.version_history.len(),
            }))
        }
        "restore" => {
            if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
                return Err(CommandError::Unsaved);
            }
            let target_id = text(args, "version")
                .ok_or_else(|| CommandError::BadArgs("action=restore 时必须提供 version".into()))?;
            let bytes = session
                .version_history
                .iter()
                .find(|v| v.id == target_id)
                .map(|v| v.bytes.clone())
                .ok_or_else(|| CommandError::BadArgs(format!("找不到版本 {target_id}")))?;
            let restored = Session::from_bytes(bytes)?;
            let history = session.version_history.clone();
            session.replace_with(restored);
            session.version_history = history;
            Ok(json!({
                "action": "restore",
                "version": target_id,
                "topics": session.doc().live_count(),
                "sheets": session.doc().sheets().len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/create/restore，收到 {other}"
        ))),
    }
}

/// 8. `file.closeFile`：关闭当前文件（检测未保存/未同步更改并提示警告）。
pub(super) fn close_file(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let discard = flag(args, "discardChanges") == Some(true);
    let dirty = session.is_dirty();
    let is_cloud = session
        .preference("saveLocation")
        .and_then(Value::as_str)
        .is_some_and(|v| v == "cloud");
    let unsynced_warning = dirty && is_cloud;

    if dirty && !discard {
        return Ok(json!({
            "closed": false,
            "needsConfirmation": true,
            "unsyncedWarning": unsynced_warning,
            "active": session.tab_index(),
        }));
    }

    let closed_tab = session.confirm_close_tab();
    if !closed_tab {
        session.replace_with(Session::blank());
    }
    Ok(json!({
        "closed": true,
        "tabClosed": closed_tab,
        "needsConfirmation": false,
        "unsyncedWarning": false,
        "active": session.tab_index(),
    }))
}

/// 9. `file.repairOpen`：尝试修复并打开损坏的 `.xmind` 或纯文本/JSON 导图文件。
pub(super) fn repair_open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    let raw = std::fs::read(path)?;

    // 优先尝试正常打开：如果本身可读，直接打开并报告 repaired=false
    if let Ok(normal) = Session::from_bytes(raw.clone())
        && normal.is_readable()
        && matches!(normal.access(), Access::Editable)
    {
        session.replace_with(normal);
        session.remember_recent(path);
        return Ok(json!({
            "path": path_str,
            "repaired": false,
            "recoveredTopics": session.doc().live_count(),
            "issues": [],
        }));
    }

    let mut issues: Vec<String> = Vec::new();
    let mut recovered_lines: Vec<String> = Vec::new();

    // 尝试按 UTF-8 JSON 解析（如散落的 content.json）
    if let Ok(text_content) = std::str::from_utf8(&raw) {
        if let Ok(val) = serde_json::from_str::<Value>(text_content) {
            issues.push("检测到非 ZIP 封装的 JSON 内容，已按主题结构重建".into());
            collect_titles_from_json(&val, &mut recovered_lines);
        } else {
            issues.push("ZIP 结构损坏，已按可读文本行恢复主题".into());
            for line in text_content.lines() {
                let t = line.trim();
                if !t.is_empty() && recovered_lines.len() < 200 {
                    recovered_lines.push(t.to_string());
                }
            }
        }
    } else {
        // 二进制损坏包：提取可见 ASCII/UTF-8 片段中的 JSON title 字段或可读文本
        issues.push("压缩包头部或目录损坏，已从残留字节提取可读标题".into());
        let lossy = String::from_utf8_lossy(&raw);
        for chunk in lossy.split("\"title\"") {
            if let Some(rest) = chunk.strip_prefix(':') {
                let trimmed = rest.trim_start();
                if let Some(after_quote) = trimmed.strip_prefix('"')
                    && let Some(end) = after_quote.find('"')
                {
                    let candidate = after_quote[..end].trim();
                    if !candidate.is_empty() && recovered_lines.len() < 200 {
                        recovered_lines.push(candidate.to_string());
                    }
                }
            }
        }
    }

    let mut repaired = Session::blank();
    let root = repaired.doc().sheets()[0].root;
    let file_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("已修复导图");
    let root_title = recovered_lines
        .first()
        .cloned()
        .unwrap_or_else(|| format!("{file_stem}（已修复）"));
    repaired.doc.apply(Op::SetTitle {
        topic: root,
        title: Some(root_title),
    })?;
    for (i, line) in recovered_lines.iter().skip(1).enumerate() {
        let (k, _) = repaired.new_topic(line.clone())?;
        repaired.doc.apply(Op::Attach {
            topic: k,
            parent: root,
            index: i,
        })?;
    }
    let count = repaired.doc().live_count();
    session.replace_with(repaired);
    Ok(json!({
        "path": path_str,
        "repaired": true,
        "recoveredTopics": count,
        "issues": issues,
    }))
}

fn collect_titles_from_json(value: &Value, out: &mut Vec<String>) {
    let mut stack = vec![value];
    while let Some(cur) = stack.pop() {
        if out.len() >= 200 {
            break;
        }
        match cur {
            Value::Object(map) => {
                if let Some(t) = map.get("title").and_then(Value::as_str) {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_string());
                    }
                }
                for v in map.values().rev() {
                    if v.is_object() || v.is_array() {
                        stack.push(v);
                    }
                }
            }
            Value::Array(arr) => {
                for v in arr.iter().rev() {
                    stack.push(v);
                }
            }
            _ => {}
        }
    }
}

/// 10. `file.openAttachment`：提取主题包内附件到本地（支持 saveOnly / saveAndOpen 模式）。
pub(super) fn open_attachment(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mode = text(args, "mode").unwrap_or("saveAndOpen");
    if !matches!(mode, "saveOnly" | "saveAndOpen") {
        return Err(CommandError::BadArgs(
            "mode 仅支持 saveOnly 或 saveAndOpen".into(),
        ));
    }
    let entry = session
        .doc()
        .topic(key)
        .and_then(resources::attachment_entry)
        .ok_or_else(|| CommandError::BadArgs("该主题没有包内附件".into()))?;
    let bytes = session
        .package()
        .entry_bytes(entry)?
        .ok_or_else(|| CommandError::BadArgs(format!("包内缺少附件条目 {entry}")))?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少保存路径 path".into()))?;
    let path = Path::new(path_str);
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.try_exists()? && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    write_export(path, &bytes, overwrite)?;
    Ok(json!({
        "topic": id_of(session, key),
        "entry": entry,
        "path": path.display().to_string(),
        "bytes": bytes.len(),
        "mode": mode,
        "openRequested": mode == "saveAndOpen",
        "slot": match session.doc().topic(key).map(Topic::slot) {
            Some(Slot::Attached) => "attached",
            Some(Slot::Aux(k)) => k.as_str(),
            None => "unknown",
        },
    }))
}
