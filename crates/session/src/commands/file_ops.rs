//! 文件管理与安全扩展引擎命令（Module 1）：
//! - 新建：`file.newFromTemplate`、`file.newFromLibrary`
//! - 存储与缓存：`file.saveLocation`、`file.fileCache`、`file.versionHistory`
//! - 安全与修复：`file.setPassword`、`file.openEncrypted`、`file.repairOpen`
//! - 关闭与附件：`file.closeFile`、`file.openAttachment`

use super::fields::{Owner, extension, set_extension, set_field, unknown_shape};
use super::{Args, doc_stats, flag, id_of, required_topic, resources, text, write_export};
use crate::cloud_store;
use crate::{Access, CommandError, Session};
use mm_model::{Op, Slot, Topic, TopicKey};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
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

/// 3. `file.saveLocation`：查询或设置保存位置（本机 local / 云端 cloud）、默认本地目录及云端存储目录。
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
    if let Some(store_dir) = text(args, "storeDir") {
        let _ = cloud_store::resolve_store_dir(session, Some(store_dir))?;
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
    let store_dir = cloud_store::peek_store_dir(session).map(|p| p.display().to_string());
    let cloud_available = cloud_store::is_cloud_available(session);
    Ok(json!({
        "location": current,
        "directory": directory,
        "storeDir": store_dir,
        "path": session.path().map(|p| p.display().to_string()),
        "cloudAvailable": cloud_available,
    }))
}

/// 4. `file.fileCache`：文件缓存（支持磁盘持久化自动备份与跨重启崩溃恢复）。
pub(super) fn file_cache(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let cache_dir = text(args, "cacheDir")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    match action {
        "list" => {
            let mut items: Vec<Value> = Vec::new();
            let mut seen = HashSet::new();
            if let Some(ref dir) = cache_dir {
                for rec in load_disk_cache_index(dir) {
                    if let Some(id) = rec.get("id").and_then(Value::as_str)
                        && seen.insert(id.to_string())
                    {
                        items.push(rec);
                    }
                }
            }
            for c in &session.file_cache {
                if seen.insert(c.id.clone()) {
                    items.push(json!({
                        "id": c.id,
                        "title": c.title,
                        "created": c.created_ms,
                        "bytes": c.bytes.len(),
                        "topics": c.topics,
                        "persisted": false,
                    }));
                }
            }
            Ok(json!({
                "action": "list",
                "count": items.len(),
                "persistedDir": cache_dir.as_ref().map(|d| d.display().to_string()),
                "items": items,
            }))
        }
        "snapshot" | "autoBackup" => {
            if action == "autoBackup" && !session.is_dirty() {
                return Ok(json!({
                    "action": "autoBackup",
                    "skipped": true,
                    "reason": "当前文档无未保存修改",
                    "count": session.file_cache.len(),
                }));
            }
            let bytes = session.package().write(session.doc())?;
            let created = now_ms();
            let seq = session.file_cache.len() + 1;
            let id = if cache_dir.is_some() {
                format!("cache-{created}-{seq}")
            } else {
                format!("cache-{seq}")
            };
            let title = text(args, "title")
                .map(str::to_string)
                .or_else(|| session.doc().sheets().first().and_then(|s| s.title.clone()))
                .unwrap_or_else(|| "未命名导图".into());
            let topics = session.doc().live_count();
            let size = bytes.len();

            let mut persisted_path: Option<String> = None;
            if let Some(ref dir) = cache_dir {
                std::fs::create_dir_all(dir)?;
                let snap_file = dir.join(format!("{id}.xmind"));
                std::fs::write(&snap_file, &bytes)?;
                let mut disk_items = load_disk_cache_index(dir);
                disk_items.push(json!({
                    "id": id,
                    "title": title,
                    "created": created,
                    "bytes": size,
                    "topics": topics,
                    "file": snap_file.display().to_string(),
                    "sourcePath": session.path().map(|p| p.display().to_string()),
                    "persisted": true,
                }));
                // 保留最近 30 份自动备份并清理旧快照
                const MAX_DISK_CACHE: usize = 30;
                if disk_items.len() > MAX_DISK_CACHE {
                    let drop_n = disk_items.len() - MAX_DISK_CACHE;
                    for old in disk_items.drain(..drop_n) {
                        if let Some(old_file) = old.get("file").and_then(Value::as_str) {
                            let _ = std::fs::remove_file(old_file);
                        }
                    }
                }
                save_disk_cache_index(dir, &disk_items)?;
                persisted_path = Some(snap_file.display().to_string());
            }

            let entry = CacheEntry {
                id: id.clone(),
                title: title.clone(),
                created_ms: created,
                topics,
                bytes,
            };
            session.file_cache.push(entry);
            Ok(json!({
                "action": action,
                "id": id,
                "title": title,
                "bytes": size,
                "persisted": persisted_path.is_some(),
                "file": persisted_path,
                "count": session.file_cache.len(),
            }))
        }
        "restore" => {
            if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
                return Err(CommandError::Unsaved);
            }
            let target_id = text(args, "id")
                .ok_or_else(|| CommandError::BadArgs("action=restore 时必须提供 id".into()))?;
            let mem_bytes = session
                .file_cache
                .iter()
                .find(|c| c.id == target_id)
                .map(|c| c.bytes.clone());
            let (bytes, from_disk) = match mem_bytes {
                Some(b) => (b, false),
                None => {
                    let dir = cache_dir.as_ref().ok_or_else(|| {
                        CommandError::BadArgs(format!("找不到缓存条目 {target_id}"))
                    })?;
                    let snap_file = dir.join(format!("{target_id}.xmind"));
                    let b = std::fs::read(&snap_file).map_err(|_| {
                        CommandError::BadArgs(format!("找不到持久化缓存条目 {target_id}"))
                    })?;
                    (b, true)
                }
            };
            let restored = Session::from_bytes(bytes)?;
            let history = session.version_history.clone();
            session.replace_with(restored);
            session.version_history = history;
            Ok(json!({
                "action": "restore",
                "id": target_id,
                "restoredFromDisk": from_disk,
                "topics": session.doc().live_count(),
                "sheets": session.doc().sheets().len(),
            }))
        }
        "clear" => {
            let mut cleared = session.file_cache.len();
            session.file_cache.clear();
            if let Some(ref dir) = cache_dir {
                let disk_items = load_disk_cache_index(dir);
                for item in &disk_items {
                    if let Some(f) = item.get("file").and_then(Value::as_str) {
                        let _ = std::fs::remove_file(f);
                    }
                }
                cleared = cleared.max(disk_items.len());
                let _ = std::fs::remove_file(dir.join("index.json"));
            }
            Ok(json!({ "action": "clear", "cleared": cleared }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/snapshot/autoBackup/restore/clear，收到 {other}"
        ))),
    }
}

fn load_disk_cache_index(dir: &Path) -> Vec<Value> {
    let idx = dir.join("index.json");
    std::fs::read(&idx)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|item| {
            item.get("file")
                .and_then(Value::as_str)
                .is_some_and(|p| Path::new(p).is_file())
        })
        .collect()
}

fn save_disk_cache_index(dir: &Path, items: &[Value]) -> Result<(), CommandError> {
    let idx = dir.join("index.json");
    let bytes = serde_json::to_vec_pretty(items)
        .map_err(|e| CommandError::Internal(format!("序列化缓存索引失败：{e}")))?;
    std::fs::write(idx, bytes)?;
    Ok(())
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

fn version_doc_key(session: &Session, explicit: Option<&str>) -> String {
    if let Some(k) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return k.to_string();
    }
    if let Some(p) = session.path() {
        let raw = p.display().to_string();
        return format!(
            "path-{}",
            &mm_format_xmind::sha256_hex(raw.as_bytes())[..16]
        );
    }
    if let Some(sheet) = session.doc().sheets().first() {
        return format!("sheet-{}", sheet.id);
    }
    "default-doc".to_string()
}

/// 7. `file.versionHistory`：持久化文档版本历史（支持跨会话/重启列出、创建与 SHA-256 校验恢复）。
pub(super) fn version_history(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let doc_key = version_doc_key(session, text(args, "docKey"));
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut index = cloud_store::load_index(&root)?;
    let online = index
        .get("syncStatus")
        .and_then(Value::as_str)
        .unwrap_or("connected")
        == "connected";

    let mut persisted_list: Vec<Value> = index
        .get("versions")
        .and_then(Value::as_object)
        .and_then(|m| m.get(&doc_key))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" => {
            // 合并持久化记录与仅在内存里的旧条目（按 id 去重）
            let mut seen: HashSet<String> = persisted_list
                .iter()
                .filter_map(|v| v.get("id").and_then(Value::as_str).map(str::to_string))
                .collect();
            let mut versions = persisted_list;
            for v in &session.version_history {
                if seen.insert(v.id.clone()) {
                    versions.push(json!({
                        "id": v.id,
                        "label": v.label,
                        "revision": v.revision,
                        "created": v.created_ms,
                        "topics": v.topics,
                        "bytes": v.bytes.len(),
                        "persisted": false,
                    }));
                }
            }
            Ok(json!({
                "action": "list",
                "docKey": doc_key,
                "storeDir": root.display().to_string(),
                "count": versions.len(),
                "versions": versions,
                "persisted": true,
                "cloudSynced": online,
            }))
        }
        "create" => {
            let bytes = cloud_store::serialize_session_package(session)?;
            let (sha, blob_path) = cloud_store::put_blob_verified(&root, &bytes)?;
            let idx = persisted_list.len().max(session.version_history.len()) + 1;
            let id = format!("v{idx}");
            let label = text(args, "label")
                .map(str::to_string)
                .unwrap_or_else(|| format!("版本 {idx}"));
            let created = now_ms();
            let revision = session.doc().revision();
            let topics = session.doc().live_count();
            let size = bytes.len();

            persisted_list.push(json!({
                "id": id,
                "label": label,
                "revision": revision,
                "created": created,
                "topics": topics,
                "bytes": size,
                "sha256": sha,
                "blobPath": blob_path.display().to_string(),
                "persisted": true,
            }));
            let mut versions_map = index
                .get("versions")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            versions_map.insert(doc_key.clone(), json!(persisted_list));
            index.insert("versions".into(), Value::Object(versions_map));
            cloud_store::save_index(&root, &index)?;

            session.version_history.push(VersionEntry {
                id: id.clone(),
                label: label.clone(),
                revision,
                created_ms: created,
                topics,
                bytes,
            });
            Ok(json!({
                "action": "create",
                "docKey": doc_key,
                "storeDir": root.display().to_string(),
                "id": id,
                "label": label,
                "bytes": size,
                "sha256": sha,
                "persisted": true,
                "cloudSynced": online,
                "count": persisted_list.len(),
            }))
        }
        "restore" => {
            if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
                return Err(CommandError::Unsaved);
            }
            let target_id = text(args, "version")
                .ok_or_else(|| CommandError::BadArgs("action=restore 时必须提供 version".into()))?;
            let (bytes, sha_opt) = if let Some(entry) = persisted_list
                .iter()
                .find(|v| v.get("id").and_then(Value::as_str) == Some(target_id))
            {
                let sha = entry.get("sha256").and_then(Value::as_str).ok_or_else(|| {
                    CommandError::BadArgs(format!("版本 {target_id} 缺少校验摘要"))
                })?;
                (
                    cloud_store::get_blob_verified(&root, sha)?,
                    Some(sha.to_string()),
                )
            } else if let Some(mem) = session.version_history.iter().find(|v| v.id == target_id) {
                (mem.bytes.clone(), None)
            } else {
                return Err(CommandError::BadArgs(format!("找不到版本 {target_id}")));
            };

            let restored = if let Some((pw, _)) = session.active_encryption() {
                Session::from_bytes_with_password(bytes, &pw)?
            } else {
                Session::from_bytes(bytes)?
            };
            let history = session.version_history.clone();
            let prev_path = session.path().map(Path::to_path_buf);
            session.replace_with(restored);
            if let Some(p) = prev_path {
                session.set_path_for_restore(p);
            }
            session.version_history = history;
            Ok(json!({
                "action": "restore",
                "docKey": doc_key,
                "version": target_id,
                "sha256": sha_opt,
                "verified": sha_opt.is_some(),
                "topics": session.doc().live_count(),
                "sheets": session.doc().sheets().len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/create/restore，收到 {other}"
        ))),
    }
}

/// 8. `file.closeFile`：关闭当前文件（真实检查未保存改动与待同步队列，保护未上传内容）。
pub(super) fn close_file(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let discard = flag(args, "discardChanges") == Some(true);
    let dirty = session.is_dirty();
    let is_cloud = session
        .preference("saveLocation")
        .and_then(Value::as_str)
        .is_some_and(|v| v == "cloud");
    let pending_sync_count = cloud_store::pending_queue_count(session);
    let unsynced_warning = pending_sync_count > 0 || (dirty && is_cloud);

    if (dirty || pending_sync_count > 0) && !discard {
        return Ok(json!({
            "closed": false,
            "needsConfirmation": true,
            "unsyncedWarning": unsynced_warning,
            "pendingSyncCount": pending_sync_count,
            "active": session.tab_index(),
        }));
    }

    // 即使确认关闭当前标签页，也保留磁盘 pendingQueue 供重连后继续同步
    let closed_tab = session.confirm_close_tab();
    if !closed_tab {
        session.replace_with(Session::blank());
    }
    Ok(json!({
        "closed": true,
        "tabClosed": closed_tab,
        "needsConfirmation": false,
        "unsyncedWarning": false,
        "pendingSyncCount": pending_sync_count,
        "pendingQueuePreserved": pending_sync_count > 0,
        "active": session.tab_index(),
    }))
}

/// 9. `file.repairOpen`：结构化抢救受损 `.xmind` 包（层级、样式、笔记、完好资源与详细损失清单）。
pub(super) fn repair_open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
        return Err(CommandError::Unsaved);
    }
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let path = Path::new(path_str);
    let raw = std::fs::read(path)?;

    // 优先尝试正常打开：如果本身可读可编辑，直接打开并报告 repaired=false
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
            "recoveredSheets": session.doc().sheets().len(),
            "recoveredResources": 0,
            "issues": [],
            "repairActions": [],
            "losses": [],
        }));
    }

    let mut issues: Vec<String> = Vec::new();
    let mut repair_actions: Vec<String> = Vec::new();
    let mut losses: Vec<String> = Vec::new();
    let mut salvaged_resources: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut json_root: Option<Value> = None;

    // 阶段 1：尝试逐条抢救受损 ZIP 内的 content.json 与 resources/... 资源
    match mm_format_xmind::salvage_zip_entries(&raw) {
        Ok(salvaged) => {
            let entries = salvaged.entries;
            for fail in salvaged.failed {
                losses.push(format!("损坏 ZIP 条目无法读取：{fail}"));
            }
            for (name, data) in &entries {
                if name.starts_with("resources/") {
                    salvaged_resources.insert(name.clone(), data.clone());
                }
            }
            if let Some(content_bytes) = entries.get("content.json") {
                match serde_json::from_slice::<Value>(content_bytes) {
                    Ok(v) => {
                        issues.push("检测到结构或引用异常的 content.json，已执行结构化修复".into());
                        json_root = Some(v);
                    }
                    Err(e) => {
                        issues.push(format!(
                            "ZIP 内 content.json 存在语法损坏（{e}），将尝试降级恢复"
                        ));
                    }
                }
            } else {
                losses.push("ZIP 包缺少 content.json".into());
            }
        }
        Err(_) => {
            // 非 ZIP 封装：尝试直接解析散落的 JSON 文件
            if let Ok(text_content) = std::str::from_utf8(&raw)
                && let Ok(val) = serde_json::from_str::<Value>(text_content)
            {
                issues.push("检测到非 ZIP 封装的 JSON 内容，已按主题树结构重建".into());
                json_root = Some(val);
            }
        }
    }

    // 阶段 2：若能得到 JSON 画布数组/对象，执行完整多画布+显式栈子树+资源+关系线修复
    if let Some(val) = json_root {
        let sheets_json: Vec<Value> = match val {
            Value::Array(arr) => arr,
            Value::Object(obj) if obj.contains_key("rootTopic") => vec![Value::Object(obj)],
            other => {
                let mut titles = Vec::new();
                collect_titles_from_json(&other, &mut titles);
                if !titles.is_empty() {
                    let children: Vec<Value> = titles
                        .iter()
                        .skip(1)
                        .map(|t| json!({ "title": t }))
                        .collect();
                    vec![json!({
                        "title": "修复画布",
                        "rootTopic": {
                            "title": titles[0],
                            "children": { "attached": children }
                        }
                    })]
                } else {
                    Vec::new()
                }
            }
        };

        if !sheets_json.is_empty() {
            let mut repaired = Session::blank();
            let mut seen_ids: HashSet<String> = HashSet::new();
            let mut used_resources: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            let mut built_sheets = 0usize;

            repaired.run_in_txn(|rep| {
                for (raw_idx, sheet_val) in sheets_json.iter().enumerate() {
                    let Some(sheet_obj) = sheet_val.as_object() else {
                        losses.push(format!("丢弃第 {} 项非对象画布条目", raw_idx + 1));
                        continue;
                    };
                    let Some(root_val) = sheet_obj.get("rootTopic").and_then(Value::as_object)
                    else {
                        losses.push(format!("丢弃缺少 rootTopic 的第 {} 张画布", raw_idx + 1));
                        continue;
                    };
                    let sheet_title = sheet_obj
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("已修复画布")
                        .to_string();

                    let (sheet_idx, dst_root) = if built_sheets == 0 {
                        rep.apply(Op::SetSheetTitle {
                            sheet: 0,
                            title: Some(sheet_title),
                        })?;
                        (0usize, rep.doc().sheets()[0].root)
                    } else {
                        let new_sheet = rep.new_sheet(sheet_title)?;
                        let r = new_sheet.root;
                        let idx = rep.doc().sheets().len();
                        rep.apply(Op::InsertSheet {
                            index: idx,
                            sheet: Box::new(new_sheet),
                        })?;
                        (idx, r)
                    };
                    built_sheets += 1;

                    let mut id_map: HashMap<String, String> = HashMap::new();
                    let mut repair_ctx = RepairContext {
                        seen_ids: &mut seen_ids,
                        id_map: &mut id_map,
                        salvaged_resources: &salvaged_resources,
                        used_resources: &mut used_resources,
                        repair_actions: &mut repair_actions,
                        losses: &mut losses,
                    };
                    rebuild_topic_tree_from_json(rep, root_val, dst_root, &mut repair_ctx)?;

                    // 保留有效画布样式/主题字段
                    for (k, v) in sheet_obj {
                        if matches!(
                            k.as_str(),
                            "id" | "title" | "rootTopic" | "relationships" | "class"
                        ) {
                            continue;
                        }
                        if k == "legend"
                            && let Some(obj) = v.as_object()
                            && obj.get("markers").is_some_and(Value::is_array)
                        {
                            let mut fixed = obj.clone();
                            fixed.insert("markers".into(), json!({}));
                            repair_actions.push("将 legend.markers 空数组修正为空对象".into());
                            let _ = set_field(
                                rep,
                                Owner::Sheet(sheet_idx),
                                "legend",
                                Some(Value::Object(fixed)),
                            );
                            continue;
                        }
                        let _ = set_field(rep, Owner::Sheet(sheet_idx), k, Some(v.clone()));
                    }

                    // 校验并过滤断链关系线
                    if let Some(rels) = sheet_obj.get("relationships").and_then(Value::as_array) {
                        let mut valid_rels = Vec::new();
                        for rel in rels {
                            let Some(rel_obj) = rel.as_object() else {
                                losses.push("丢弃格式错误的关系线条目".into());
                                continue;
                            };
                            let e1 = rel_obj
                                .get("end1Id")
                                .and_then(Value::as_str)
                                .and_then(|id| id_map.get(id));
                            let e2 = rel_obj
                                .get("end2Id")
                                .and_then(Value::as_str)
                                .and_then(|id| id_map.get(id));
                            if let (Some(new_e1), Some(new_e2)) = (e1, e2) {
                                let mut cloned = rel_obj.clone();
                                cloned.insert("id".into(), json!(rep.fresh_id()));
                                cloned.insert("end1Id".into(), json!(new_e1));
                                cloned.insert("end2Id".into(), json!(new_e2));
                                valid_rels.push(Value::Object(cloned));
                            } else {
                                let rel_id = rel_obj
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("<unnamed>");
                                losses.push(format!("丢弃端点缺失的关系线 {rel_id}"));
                            }
                        }
                        if !valid_rels.is_empty() {
                            let endpoints: Vec<TopicKey> = valid_rels
                                .iter()
                                .flat_map(|r| {
                                    [
                                        r.get("end1Id").and_then(Value::as_str),
                                        r.get("end2Id").and_then(Value::as_str),
                                    ]
                                })
                                .flatten()
                                .filter_map(|tid| rep.doc().find(tid))
                                .collect();
                            rep.apply(Op::SetRelationshipList {
                                sheet: sheet_idx,
                                value: Some(Value::Array(valid_rels)),
                            })?;
                            for ep in endpoints {
                                if !rep.doc().topic(ep).is_some_and(|t| t.pinned) {
                                    rep.apply(Op::SetPinned {
                                        topic: ep,
                                        pinned: true,
                                    })?;
                                }
                            }
                        }
                    }
                }
                Ok(())
            })?;

            if built_sheets > 0 {
                // 把所有完好抢救出的资源写入修复后文件包
                for (entry_path, data) in &used_resources {
                    let _ = repaired.stage_package_entry(entry_path.clone(), data.clone());
                }
                let recovered_topics = repaired.doc().live_count();
                let recovered_sheets = repaired.doc().sheets().len();
                let recovered_resources = used_resources.len();
                session.replace_with(repaired);
                return Ok(json!({
                    "path": path_str,
                    "repaired": true,
                    "recoveredTopics": recovered_topics,
                    "recoveredSheets": recovered_sheets,
                    "recoveredResources": recovered_resources,
                    "issues": issues,
                    "repairActions": repair_actions,
                    "losses": losses,
                }));
            }
        }
    }

    // 阶段 3：严重损坏（非有效 JSON / ZIP 目录损坏），降级提取可读文本行或残留 title 字段
    let mut recovered_lines: Vec<String> = Vec::new();
    if let Ok(text_content) = std::str::from_utf8(&raw) {
        issues.push("ZIP 结构损坏，已按可读文本行恢复主题".into());
        losses.push("原文件结构与包内资源无法解析，仅恢复文本行".into());
        for line in text_content.lines() {
            let t = line.trim();
            if !t.is_empty() && recovered_lines.len() < 200 {
                recovered_lines.push(t.to_string());
            }
        }
    } else {
        issues.push("压缩包头部或目录损坏，已从残留字节提取可读标题".into());
        losses.push("压缩包目录损坏，无法恢复原层级结构、样式与二进制资源".into());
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
        "recoveredSheets": 1,
        "recoveredResources": 0,
        "issues": issues,
        "repairActions": repair_actions,
        "losses": losses,
    }))
}

struct RepairContext<'a> {
    seen_ids: &'a mut HashSet<String>,
    id_map: &'a mut HashMap<String, String>,
    salvaged_resources: &'a BTreeMap<String, Vec<u8>>,
    used_resources: &'a mut BTreeMap<String, Vec<u8>>,
    repair_actions: &'a mut Vec<String>,
    losses: &'a mut Vec<String>,
}

fn rebuild_topic_tree_from_json(
    rep: &mut Session,
    root_obj: &Map<String, Value>,
    dst_root: TopicKey,
    ctx: &mut RepairContext<'_>,
) -> Result<(), CommandError> {
    let mut stack: Vec<(&Map<String, Value>, TopicKey)> = vec![(root_obj, dst_root)];
    while let Some((src_obj, dst_key)) = stack.pop() {
        let dst_id = rep
            .doc()
            .topic(dst_key)
            .map(|t| t.id.clone())
            .unwrap_or_default();
        if let Some(orig_id) = src_obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if !ctx.seen_ids.insert(orig_id.to_string()) {
                ctx.repair_actions.push(format!(
                    "检测到重复主题 ID {orig_id}，已重新分配唯一 ID {dst_id}"
                ));
            } else {
                ctx.id_map.insert(orig_id.to_string(), dst_id.clone());
            }
        } else {
            ctx.repair_actions
                .push(format!("检测到缺失 ID 主题，已生成新 ID {dst_id}"));
        }

        let title = src_obj
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string);
        rep.apply(Op::SetTitle {
            topic: dst_key,
            title,
        })?;
        if src_obj.get("branch").and_then(Value::as_str) == Some("folded") {
            rep.apply(Op::SetFolded {
                topic: dst_key,
                folded: true,
            })?;
        }
        if let Some(st) = src_obj.get("structureClass").and_then(Value::as_str) {
            rep.apply(Op::SetStructure {
                topic: dst_key,
                structure: Some(st.to_string()),
            })?;
        }

        // 恢复样式、笔记、标签、标记、图片、附件等字段，并核对资源是否存在
        for (k, v) in src_obj {
            if matches!(
                k.as_str(),
                "id" | "title"
                    | "children"
                    | "branch"
                    | "structureClass"
                    | "summaries"
                    | "boundaries"
            ) {
                continue;
            }
            if k == "href"
                && let Some(h) = v.as_str()
                && let Some(entry_name) = h.strip_prefix("xap:resources/")
            {
                let full = format!("resources/{entry_name}");
                if let Some(data) = ctx.salvaged_resources.get(&full) {
                    ctx.used_resources
                        .entry(full)
                        .or_insert_with(|| data.clone());
                    let _ = set_field(rep, Owner::Topic(dst_key), "href", Some(v.clone()));
                } else {
                    ctx.losses.push(format!("清除丢失包内附件的断链引用：{h}"));
                }
                continue;
            }
            if k == "image"
                && let Some(img_obj) = v.as_object()
                && let Some(src) = img_obj.get("src").and_then(Value::as_str)
                && let Some(entry_name) = src.strip_prefix("xap:resources/")
            {
                let full = format!("resources/{entry_name}");
                if let Some(data) = ctx.salvaged_resources.get(&full) {
                    ctx.used_resources
                        .entry(full)
                        .or_insert_with(|| data.clone());
                    let _ = set_field(rep, Owner::Topic(dst_key), "image", Some(v.clone()));
                } else {
                    ctx.losses
                        .push(format!("清除丢失包内图片的断链引用：{src}"));
                }
                continue;
            }
            let _ = set_field(rep, Owner::Topic(dst_key), k, Some(v.clone()));
        }

        if let Some(attached) = src_obj
            .get("children")
            .and_then(|c| c.get("attached"))
            .and_then(Value::as_array)
        {
            let mut next_children = Vec::with_capacity(attached.len());
            for (idx, child_val) in attached.iter().enumerate() {
                let Some(child_obj) = child_val.as_object() else {
                    ctx.losses.push("丢弃非对象类型的损坏子主题".into());
                    continue;
                };
                let c_title = child_obj
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let (ck, _) = rep.new_topic(c_title)?;
                rep.apply(Op::Attach {
                    topic: ck,
                    parent: dst_key,
                    index: idx,
                })?;
                next_children.push((child_obj, ck));
            }
            for item in next_children.into_iter().rev() {
                stack.push(item);
            }
        }
    }
    Ok(())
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
        .map(str::to_string)
        .ok_or_else(|| CommandError::BadArgs("该主题没有包内附件".into()))?;
    let bytes = session
        .package()
        .entry_bytes(&entry)?
        .ok_or_else(|| CommandError::BadArgs(format!("包内缺少附件条目 {entry}")))?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少保存路径 path".into()))?;
    let path = Path::new(path_str);
    let confirmed = flag(args, "confirmed") == Some(true);
    let want_trust = flag(args, "trust") == Some(true);
    if confirmed && want_trust {
        super::import_ext::trust_security_target(session, path_str)?;
    }
    let path_verdict = super::import_ext::evaluate_security_target(session, path_str);
    let entry_verdict = super::import_ext::evaluate_security_target(session, &entry);
    let high_risk = path_verdict.risk == "high" || entry_verdict.risk == "high";
    let is_trusted = path_verdict.trusted || entry_verdict.trusted;
    if mode == "saveAndOpen" && high_risk && !is_trusted && !confirmed {
        return Err(CommandError::BadArgs(format!(
            "安全拦截：附件 {entry}（目标：{path_str}）属于可执行文件或高风险类型，禁止直接打开。请传 confirmed: true 确认或改用 mode: saveOnly"
        )));
    }
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.try_exists()? && !overwrite {
        return Err(CommandError::BadArgs(format!(
            "{} 已存在；确认覆盖请加 overwrite: true",
            path.display()
        )));
    }
    write_export(path, &bytes, overwrite)?;
    let open_allowed = mode == "saveAndOpen" && (!path_verdict.requires_prompt || confirmed);

    // 真实发起系统打开（P1 #37）：macOS `open`、Windows `cmd /c start`、其他 `xdg-open`。
    // `opener` 参数是测试/集成显式指定的打开器（不拼接 shell、直接 spawn），
    // 省略时按平台默认。启动失败如实反馈 openError，绝不假装成功；
    // 打开器只负责启动进程，目标应用是否成功打开属系统行为，headless 无法验证的部分如实标注。
    let mut open_attempted = false;
    let mut open_spawned = false;
    let mut open_error: Option<String> = None;
    let mut opener_used: Option<String> = None;
    if mode == "saveAndOpen" && open_allowed {
        open_attempted = true;
        let opener = text(args, "opener").map(str::to_string).or_else(|| {
            Some(
                if cfg!(target_os = "macos") {
                    "/usr/bin/open"
                } else if cfg!(target_os = "windows") {
                    "cmd"
                } else {
                    "xdg-open"
                }
                .to_string(),
            )
        });
        if let Some(program) = opener {
            opener_used = Some(program.clone());
            let spawn = if cfg!(target_os = "windows") && program == "cmd" {
                std::process::Command::new(&program)
                    .args(["/c", "start", "", ""])
                    .arg(path)
                    .spawn()
            } else {
                std::process::Command::new(&program).arg(path).spawn()
            };
            match spawn {
                Ok(_child) => open_spawned = true,
                Err(e) => open_error = Some(format!("系统打开启动失败：{e}")),
            }
        }
    }

    Ok(json!({
        "topic": id_of(session, key),
        "entry": entry,
        "path": path.display().to_string(),
        "bytes": bytes.len(),
        "mode": mode,
        "openRequested": mode == "saveAndOpen",
        "openAllowed": open_allowed,
        "openAttempted": open_attempted,
        "openSpawned": open_spawned,
        "openError": open_error,
        "opener": opener_used,
        "openVerifiedInGui": false,
        "security": path_verdict.to_json(),
        "slot": match session.doc().topic(key).map(Topic::slot) {
            Some(Slot::Attached) => "attached",
            Some(Slot::Aux(k)) => k.as_str(),
            None => "unknown",
        },
    }))
}
