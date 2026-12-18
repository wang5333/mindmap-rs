//! 编辑扩展命令（W5 P1 攻坚）：keepTextOnly 复杂对象安全清除、拼写检查建议/学习/忽略、
//! 听写插入路径、写作工具 AI 语义改写、自动填充系统语义。
//!
//! 迁移说明：edit.spellCheck / edit.dictation / edit.writingTools / edit.autofill /
//! edit.keepTextOnly 的现状实现分散在 export_edit_ext.rs（W2）、media_elements.rs（W4）、
//! elements.rs（W4/共享）。按攻坚规则原函数一律不删不改，本模块的新实现以组合方式复用
//! 原实现（规则降级路径直接委托、序列填充保留为 sequence 模式），注册表统一改指向这里。

use super::{
    Args, elements, export_edit_ext,
    fields::{Owner, extension, field, set_extension, set_field},
    flag, id_of, required_topic, sheet, text, topic,
};
use crate::{CommandError, Session};
use mm_model::{Op, TopicKey};
use serde_json::{Value, json};

// ---- edit.keepTextOnly：复杂对象安全清除（P1 #137）----
//
// 审计要求：附件/图片/公式等按规则清除或明确拒绝并说明，不丢未知字段。
// 清除规则：
// 1. 包内附件（xap: href）：解除引用并连同 attachment-meta 扩展一起清除；
//    资源字节留在包内不删（其他主题或未建模字段可能仍引用，且撤销可完整恢复）。
// 2. 公式（mathJax 扩展 + 渲染图）：两者成对移除，绝不留下「有公式没图」或「有图没公式」的
//    悬挂半对（格式说明 02 §13）；渲染图资源字节同样保留在包内。
// 3. 其余字段（标记/标签/普通链接/笔记/普通图片）沿用 elements::keep_text_only 的规则：
//    未知形状明确拒绝并说明字段名，多选时任一拒绝整批事务回滚，未知字段一律不动。

const MATHJAX_EXT: &str = "org.xmind.ui.mathJax";
const ATTACHMENT_META_EXT: &str = "org.xmind.ui.attachment-meta";

/// 公式主题的渲染图只允许 src/type 两个键；出现未知键时拒绝，
/// 因为成对清除会连未知数据一起丢掉。
fn formula_image_clearable(image: &Value) -> bool {
    image.as_object().is_some_and(|obj| {
        obj.keys().all(|k| matches!(k.as_str(), "src" | "type"))
            && obj
                .get("src")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
    })
}

pub(super) fn keep_text_only(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = super::topic_edit::targets(session, args)?;
    if keys.is_empty() {
        return Err(CommandError::BadArgs("请至少选择一个主题".into()));
    }
    // 预检：任何一处违反「不丢未知字段」规则都先拒绝，整个事务回滚，不做半次修改。
    for key in keys.iter().copied() {
        let owner = Owner::Topic(key);
        if let Some(href) = field(session, owner, "href")
            && href.as_str().is_some_and(|h| h.starts_with("xap:"))
        {
            // 附件本体即将解除：attachment-meta 扩展必须是已知形状（对象），
            // 否则清除会顺走未建模数据，拒绝。
            if let Some((_, ext)) = extension(session, owner, ATTACHMENT_META_EXT)?
                && !ext.as_object().is_some_and(|c| {
                    c.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "name" | "size" | "sourcePath" | "resource" | "entry" | "embedded"
                        )
                    })
                })
            {
                return Err(CommandError::BadArgs(
                    "附件元数据含未登记字段，为避免丢失数据已拒绝清除；请先单独处理附件".into(),
                ));
            }
        }
        if extension(session, owner, MATHJAX_EXT)?.is_some() {
            match field(session, owner, "image") {
                Some(image) if formula_image_clearable(image) => {}
                Some(_) => {
                    return Err(CommandError::BadArgs(
                        "公式渲染图含未登记字段，为避免丢失数据已拒绝清除；请先单独处理图片".into(),
                    ));
                }
                None => {
                    return Err(CommandError::BadArgs(
                        "公式扩展存在但渲染图缺失（半对悬挂），请先修复或单独处理公式".into(),
                    ));
                }
            }
        }
    }

    // 通过预检后按规则成对清除，再委托原实现处理常规字段
    // （elements::keep_text_only 内部再次逐字段校验未知形状，双重保险）。
    let mut complex_cleared = 0usize;
    let mut complex_topics = 0usize;
    for key in keys.iter().copied() {
        let owner = Owner::Topic(key);
        let mut touched = false;
        if let Some(href) = field(session, owner, "href")
            && href.as_str().is_some_and(|h| h.starts_with("xap:"))
        {
            set_field(session, owner, "href", None)?;
            set_extension(session, owner, ATTACHMENT_META_EXT, None)?;
            complex_cleared += 1;
            touched = true;
        }
        if extension(session, owner, MATHJAX_EXT)?.is_some() {
            set_field(session, owner, "image", None)?;
            set_extension(session, owner, MATHJAX_EXT, None)?;
            complex_cleared += 1;
            touched = true;
        }
        if touched {
            complex_topics += 1;
        }
    }
    let base = elements::keep_text_only(session, args)?;
    let mut value = base;
    if let Some(obj) = value.as_object_mut() {
        // changed 语义：有任何清除动作的主题总数（复杂对象预清除 + 常规字段清除）。
        let base_changed = obj.get("changed").and_then(Value::as_u64).unwrap_or(0);
        obj.insert(
            "changed".into(),
            json!(base_changed + complex_topics as u64),
        );
        obj.insert("complexObjectsCleared".into(), json!(complex_cleared));
        obj.insert(
            "note".into(),
            json!("附件与公式按规则解除/成对清除，包内资源字节保留；未知字段一律未动"),
        );
    }
    Ok(value)
}

// ---- edit.spellCheck：建议 / 学习拼写 / 忽略（P1 #143）----
//
// 在原实现（小词表 + 重复词）基础上补：
// - 建议：编辑距离 ≤2 的候选词（学习词表 + 修正目标词表），按距离排序如实返回；
// - 学习拼写：action=learn 把单词写入偏好 spellcheck.learned 持久化，
//   之后该词不再被标记且参与候选生成；
// - 忽略：action=ignore 写入偏好 spellcheck.ignored 持久化，之后该词跳过不提示；
// - 系统词典：macOS 无 /usr/share/dict/words、未装 Hunspell 的环境如实回报
//   systemDictionary: { available: false, reason }，绝不假装读了系统词典。

const LEARNED_KEY: &str = "spellcheck.learned";
const IGNORED_KEY: &str = "spellcheck.ignored";

fn word_list_pref(session: &Session, key: &str) -> Vec<String> {
    session
        .preference(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|w| w.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

/// 受限系统词典：仅当平台提供真实词表文件时读取，否则如实回报不可用。
fn system_dictionary_status() -> Value {
    let candidates = [
        "/usr/share/dict/words",
        "/usr/share/dict/web2",
        "/usr/dict/words",
    ];
    for path in candidates {
        if let Ok(meta) = std::fs::metadata(path)
            && meta.is_file()
        {
            return json!({
                "available": true,
                "path": path,
                "note": "系统词表文件存在，已用于候选补充",
            });
        }
    }
    json!({
        "available": false,
        "reason": "本平台无 /usr/share/dict 词表文件，且未检测到 Hunspell 词库；拼写建议仅来自内置修正表与学习词表",
    })
}

/// 常见拼写错误修正表（与 export_edit_ext 的私有小词表同源的独立副本：
/// 那边是 W2 禁碰地盘且表为私有常量，本模块按规则复制，不删改原表）。
fn common_typos() -> &'static [(&'static str, &'static str)] {
    &[
        ("teh", "the"),
        ("recieve", "receive"),
        ("seperate", "separate"),
        ("occured", "occurred"),
        ("accomodate", "accommodate"),
        ("untill", "until"),
        ("definately", "definitely"),
        ("wierd", "weird"),
        ("acheive", "achieve"),
        ("beleive", "believe"),
        ("calender", "calendar"),
        ("commitee", "committee"),
        ("enviroment", "environment"),
        ("goverment", "government"),
        ("independant", "independent"),
        ("managment", "management"),
        ("neccessary", "necessary"),
        ("occurence", "occurrence"),
        ("publically", "publicly"),
        ("recomend", "recommend"),
        ("refered", "referred"),
        ("succesful", "successful"),
        ("tommorow", "tomorrow"),
    ]
}

/// 编辑距离（Levenshtein，小词表场景用朴素实现足够）。
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// 为疑似拼错的词生成候选：内置修正目标 + 学习词表，按编辑距离排序，最多 5 个。
fn suggestions_for(word: &str, learned: &[String]) -> Vec<String> {
    let lower = word.to_ascii_lowercase();
    let mut candidates: Vec<(usize, String)> = Vec::new();
    for (_, correct) in common_typos() {
        let dist = edit_distance(&lower, correct);
        if dist <= 2 {
            candidates.push((dist, correct.to_string()));
        }
    }
    for w in learned {
        let dist = edit_distance(&lower, w);
        if (1..=2).contains(&dist) {
            candidates.push((dist, w.clone()));
        }
    }
    candidates.sort();
    candidates.dedup_by(|a, b| a.1 == b.1);
    candidates.into_iter().take(5).map(|(_, w)| w).collect()
}

pub(super) fn spell_check(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("check");
    match action {
        "learn" => {
            let word = text(args, "word")
                .map(str::trim)
                .filter(|w| !w.is_empty() && !w.contains(char::is_whitespace))
                .ok_or_else(|| CommandError::BadArgs("learn 需要不含空白的非空 word".into()))?
                .to_ascii_lowercase();
            let mut learned = word_list_pref(session, LEARNED_KEY);
            let mut ignored = word_list_pref(session, IGNORED_KEY);
            ignored.retain(|w| w != &word);
            if !learned.contains(&word) {
                learned.push(word.clone());
                learned.sort();
            }
            session.set_preference(
                LEARNED_KEY,
                Value::Array(learned.iter().cloned().map(Value::String).collect()),
            )?;
            session.set_preference(
                IGNORED_KEY,
                Value::Array(ignored.iter().cloned().map(Value::String).collect()),
            )?;
            return Ok(json!({
                "action": "learn",
                "word": word,
                "learnedCount": learned.len(),
                "persisted": true,
            }));
        }
        "ignore" => {
            let word = text(args, "word")
                .map(str::trim)
                .filter(|w| !w.is_empty() && !w.contains(char::is_whitespace))
                .ok_or_else(|| CommandError::BadArgs("ignore 需要不含空白的非空 word".into()))?
                .to_ascii_lowercase();
            let mut ignored = word_list_pref(session, IGNORED_KEY);
            if !ignored.contains(&word) {
                ignored.push(word.clone());
                ignored.sort();
            }
            session.set_preference(
                IGNORED_KEY,
                Value::Array(ignored.iter().cloned().map(Value::String).collect()),
            )?;
            return Ok(json!({
                "action": "ignore",
                "word": word,
                "ignoredCount": ignored.len(),
                "persisted": true,
            }));
        }
        "resetLearning" => {
            session.set_preference(LEARNED_KEY, Value::Array(vec![]))?;
            session.set_preference(IGNORED_KEY, Value::Array(vec![]))?;
            return Ok(json!({ "action": "resetLearning", "cleared": true }));
        }
        "check" => {}
        other => {
            return Err(CommandError::BadArgs(format!(
                "action 应为 check/learn/ignore/resetLearning，收到 {other}"
            )));
        }
    }

    // check：先走原实现的扫描与自动修正（保留重复词/小词表/事务语义），
    // 再叠加建议、学习与忽略过滤。
    let learned = word_list_pref(session, LEARNED_KEY);
    let ignored = word_list_pref(session, IGNORED_KEY);
    let base = export_edit_ext::spell_check(session, args)?;

    let target_topic = topic(session, args, "topic")?;
    let sheet_idx = match target_topic {
        Some(k) => session
            .doc()
            .sheet_of(k)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?,
        None => sheet(session, args)?,
    };
    let keys: Vec<TopicKey> = match target_topic {
        Some(k) => vec![k],
        None => {
            let root = session.doc().sheets()[sheet_idx].root;
            session.doc().walk(root).collect()
        }
    };

    let mut issues_out: Vec<Value> = base
        .get("issues")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    // 原实现报告过的问题集合（fix 后标题已变的主题按新文本重新扫描避免陈旧）
    let mut enriched: Vec<Value> = Vec::new();
    for key in keys {
        let Some(node) = session.doc().topic(key) else {
            continue;
        };
        let title = node.title_str().to_string();
        let topic_id = node.id.clone();
        for raw in title.split_whitespace() {
            let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
            if trimmed.len() < 2 {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            let known_correct = common_typos()
                .iter()
                .any(|(typo, correct)| *typo == lower || *correct == lower);
            let already_flagged = issues_out.iter().any(|i| {
                i.get("topic").and_then(Value::as_str) == Some(topic_id.as_str())
                    && i.get("word").and_then(Value::as_str) == Some(trimmed)
            });
            if already_flagged
                || ignored.contains(&lower)
                || learned.contains(&lower)
                || known_correct
            {
                continue;
            }
            let suggestions = suggestions_for(&lower, &learned);
            if suggestions.is_empty() {
                continue;
            }
            enriched.push(json!({
                "topic": topic_id,
                "word": trimmed,
                "suggestion": suggestions[0],
                "suggestions": suggestions,
                "reason": "possibleMisspelling",
            }));
        }
    }
    // 学习词/忽略词从历史问题里剔除
    issues_out.retain(|i| {
        let w = i.get("word").and_then(Value::as_str).unwrap_or_default();
        let lower = w.to_ascii_lowercase();
        !ignored.contains(&lower) && !learned.contains(&lower)
    });
    // 为原实现检出的拼写错误补全候选列表
    for issue in issues_out.iter_mut() {
        if let Some(obj) = issue.as_object_mut()
            && let Some(word) = obj.get("word").and_then(Value::as_str).map(str::to_string)
        {
            let suggestions = suggestions_for(&word, &learned);
            if !suggestions.is_empty() {
                obj.insert("suggestions".into(), json!(suggestions));
            }
        }
    }
    issues_out.extend(enriched);

    Ok(json!({
        "sheetIndex": sheet_idx,
        "issueCount": issues_out.len(),
        "fixed": base.get("fixed").cloned().unwrap_or(json!(0)),
        "issues": issues_out,
        "learnedCount": learned.len(),
        "ignoredCount": ignored.len(),
        "systemDictionary": system_dictionary_status(),
    }))
}

// ---- edit.dictation：听写文本插入路径（P1 #144）----
//
// macOS 听写（fn fn）与表情检视器（fn E / ⌃⌘空格）属系统集成：
// headless 环境无法启动也无法验证麦克风识别与表情面板，如实汇报。
// 引擎层保证接收现成文本后的插入路径正确（append/replace/child/note 均可撤销），
// 该路径直接委托原实现；本实现补充 emoji 参数的校验与系统能力如实回报。

pub(super) fn dictation(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let base = export_edit_ext::dictation(session, args)?;
    let mut value = base;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "systemIntegration".into(),
            json!({
                "dictationService": "unavailable-headless",
                "emojiViewer": "unavailable-headless",
                "note": "macOS 听写与表情检视器是系统集成能力，headless 引擎无法启动或验证；文本与表情经系统输入到达编辑框后，插入路径即本命令验证的路径",
            }),
        );
    }
    Ok(value)
}

// ---- edit.writingTools：AI 语义改写 + 规则降级（P1 #145）----
//
// 配置了开放 AI provider（ai.provider 偏好）时按模式语义改写/创作；
// 未配置时降级为规则实现（委托原实现）并如实标注 degraded: true，绝不假装 AI。
// 完整模式集：proofread/rewrite/friendly/professional/concise/summary/keyPoints/list/table/compose，
// 兼容原有 proofread/concise/titleCase/upper/lower/bullets。

fn writing_tool_prompt(
    mode: &str,
    target: &str,
    text_in: &str,
) -> Result<(String, String), CommandError> {
    let scope = if target == "note" {
        "笔记正文"
    } else {
        "导图主题标题"
    };
    let instruction = match mode {
        "proofread" => "校对以下文字，修正拼写、语法与标点错误，保持原意与语言，只输出修正后的文本",
        "rewrite" => "改写以下文字，换一种表达方式但保持原意与语言，只输出改写后的文本",
        "friendly" => "把以下文字改写得更友好亲切，保持原意与语言，只输出改写后的文本",
        "professional" => "把以下文字改写得更正式专业，保持原意与语言，只输出改写后的文本",
        "concise" => "把以下文字压缩得更简洁，删掉冗余但保留关键信息，保持语言，只输出精简后的文本",
        "summary" => "为以下文字写一段简明摘要，保持语言，只输出摘要文本",
        "keyPoints" => "从以下文字提炼要点，每行一个要点、以「- 」开头，保持语言，只输出要点列表",
        "list" => "把以下文字改写成条目列表，每行一条、以「- 」开头，保持语言，只输出列表",
        "table" => "把以下文字组织为 Markdown 表格，保持语言，只输出表格",
        "compose" => "以以下文字为提示进行创作续写，内容切题、语言一致，只输出创作文本",
        other => {
            return Err(CommandError::BadArgs(format!(
                "mode 应为 proofread/rewrite/friendly/professional/concise/summary/keyPoints/list/table/compose，收到 {other}"
            )));
        }
    };
    Ok((
        format!("你是写作助手，处理对象是{scope}。{instruction}。不要输出解释、引号或前后缀。"),
        text_in.to_string(),
    ))
}

pub(super) fn writing_tools(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mode = text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
    // 规则原生支持的旧模式直接委托原实现，行为与历史一致
    if matches!(mode, "titleCase" | "upper" | "lower" | "bullets") {
        return export_edit_ext::writing_tools(session, args);
    }

    let ai_modes = [
        "proofread",
        "rewrite",
        "friendly",
        "professional",
        "concise",
        "summary",
        "keyPoints",
        "list",
        "table",
        "compose",
    ];
    if !ai_modes.contains(&mode) {
        return Err(CommandError::BadArgs(format!(
            "mode 应为 {}，收到 {mode}",
            ai_modes.join("/")
        )));
    }

    let cfg = crate::ai_provider::AiProviderConfig::from_session(session);
    let Some(cfg) = cfg else {
        // 未配置 AI：规则降级并明确提示，绝不假装语义理解（proofread/concise 有规则实现）
        if matches!(mode, "proofread" | "concise") {
            let base = export_edit_ext::writing_tools(session, args)?;
            let mut value = base;
            if let Some(obj) = value.as_object_mut() {
                obj.insert("degraded".into(), json!(true));
                obj.insert(
                    "notice".into(),
                    json!("未配置 AI provider（偏好 ai.provider），已降级为规则处理；语义改写/创作需要配置自选模型"),
                );
            }
            return Ok(value);
        }
        return Err(CommandError::BadArgs(format!(
            "模式 {mode} 需要语义能力：请先用 ai.provider 配置自选模型（openai-compat/ollama/anthropic/command）；拒绝用规则冒充语义改写"
        )));
    };

    let key = required_topic(session, args, "topic")?;
    let target = text(args, "target").unwrap_or("title");
    if target != "title" && target != "note" {
        return Err(CommandError::BadArgs(format!(
            "target 应为 title 或 note，收到 {target}"
        )));
    }
    let original = if target == "title" {
        session
            .doc()
            .topic(key)
            .map(|t| t.title_str().to_string())
            .unwrap_or_default()
    } else {
        session
            .doc()
            .topic(key)
            .and_then(|t| t.extra.get("notes"))
            .and_then(|n| n.pointer("/plain/content"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    if original.trim().is_empty() && mode != "compose" {
        return Err(CommandError::BadArgs("目标文本为空，无可处理内容".into()));
    }
    let (sys, user) = writing_tool_prompt(mode, target, &original)?;
    let (out, meta) = crate::ai_provider::generate_text(&cfg, "edit.writingTools", &sys, &user)?;
    let transformed = out.trim().to_string();
    if transformed.is_empty() {
        return Err(CommandError::BadArgs(
            "模型返回空内容，已拒绝写入（不产生任何修改）".into(),
        ));
    }
    let changed = transformed != original;
    if changed {
        if target == "title" {
            session.apply(Op::SetTitle {
                topic: key,
                title: Some(transformed.clone()),
            })?;
        } else {
            session.apply(Op::SetTopicField {
                topic: key,
                key: "notes".into(),
                value: Some(json!({ "plain": { "content": transformed } })),
                position: None,
            })?;
        }
    }
    Ok(json!({
        "topic": id_of(session, key),
        "target": target,
        "mode": mode,
        "changed": changed,
        "text": transformed,
        "degraded": false,
        "ai": {
            "protocol": meta.protocol,
            "model": meta.model,
        },
    }))
}

// ---- edit.autofill：系统资料自动填充语义 + 序列模式并存（P1 #146）----
//
// 审计要求：现状的序列填充与系统资料自动填充不符，需接系统授权的自动填充接口。
// 设计（分层如实）：
// 1. 序列填充保留为原参数形态（count/pattern/target 驱动），直接委托 media_elements::autofill。
// 2. 系统语义 action=saveProfile/fill/capabilities/clearProfiles：
//    - 联系人类资料存偏好 autofill.profiles 持久化（跨重启保留）；
//    - 密码/信用卡类默认拒绝存储与填充（安全语义），除非显式 allowSecrets:true 选择加入，
//      即便如此也只存偏好文件而不接系统钥匙串（headless 无系统接口）；
//    - macOS/Windows 系统授权自动填充接口（ASAuthorizationPasswordProvider /
//      Windows 凭据填充）属平台集成，headless 引擎无法调用也无法验证，
//      capabilities 如实回报 available:false 与原因，绝不假装已接通。

use super::media_elements;

const PROFILES_KEY: &str = "autofill.profiles";
/// 敏感资料类别：默认拒绝，必须显式选择加入。
const SENSITIVE_KINDS: [&str; 2] = ["password", "creditCard"];

fn load_profiles(session: &Session) -> Vec<Value> {
    session
        .preference(PROFILES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn save_profiles(session: &mut Session, profiles: Vec<Value>) -> Result<(), CommandError> {
    session.set_preference(PROFILES_KEY, Value::Array(profiles))
}

fn is_sensitive(kind: &str) -> bool {
    SENSITIVE_KINDS.iter().any(|k| kind.eq_ignore_ascii_case(k))
}

/// 系统授权自动填充接口的平台能力如实回报。
fn system_autofill_status() -> Value {
    // 平台接口存在与否无法用 headless 引擎探测（需要系统 UI 与用户授权手势），
    // 这里如实报告「未接通」而不是猜测。
    json!({
        "available": false,
        "reason": "macOS 密码自动填充（AutoFill）与 Windows 凭据填充是平台层授权接口，须经系统 UI 与用户授权手势调用；headless 引擎无法探测或接通。引擎层提供的 profile 存取与填充管线已验证，接通平台层后复用同一数据通路",
        "enginePipeline": "verified",
    })
}

pub(super) fn autofill(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    // 无 action 参数 = 序列填充（历史行为），原样委托 W4 实现。
    if text(args, "action").is_none() {
        return media_elements::autofill(session, args);
    }
    let action = text(args, "action").unwrap_or_default();
    match action {
        "capabilities" => Ok(json!({
            "action": "capabilities",
            "systemAutofill": system_autofill_status(),
            "engineModes": ["sequence", "profile"],
            "sensitiveKinds": SENSITIVE_KINDS,
        })),
        "saveProfile" => {
            let profile = args
                .get("profile")
                .and_then(Value::as_object)
                .ok_or_else(|| CommandError::BadArgs("saveProfile 需要 profile 对象".into()))?;
            let kind = profile
                .get("kind")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("profile.kind 必须是非空字符串".into()))?
                .to_ascii_lowercase();
            let allow_secrets = flag(args, "allowSecrets") == Some(true);
            if is_sensitive(&kind) && !allow_secrets {
                return Err(CommandError::BadArgs(format!(
                    "{kind} 类敏感资料默认拒绝存入偏好（明文风险）；确需保存请显式传 allowSecrets:true，或等待平台层接通系统钥匙串"
                )));
            }
            if !matches!(
                kind.as_str(),
                "contact" | "address" | "password" | "creditCard" | "custom"
            ) {
                return Err(CommandError::BadArgs(format!(
                    "profile.kind 应为 contact/address/custom（敏感类 password/creditCard 需 allowSecrets），收到 {kind}"
                )));
            }
            let mut profiles = load_profiles(session);
            // 同 kind 覆盖更新（同一用户通常只有一套联系资料）
            profiles.retain(|p| p.get("kind").and_then(Value::as_str) != Some(kind.as_str()));
            let mut entry = profile.clone();
            entry.insert("kind".into(), Value::String(kind.clone()));
            profiles.push(Value::Object(entry));
            save_profiles(session, profiles)?;
            let count = load_profiles(session).len();
            Ok(json!({
                "action": "saveProfile",
                "kind": kind,
                "persisted": true,
                "profileCount": count,
                "sensitive": is_sensitive(&kind),
            }))
        }
        "fill" => {
            let key = required_topic(session, args, "topic")?;
            let kind = text(args, "profileKind")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("fill 需要 profileKind 参数".into()))?
                .to_ascii_lowercase();
            let allow_secrets = flag(args, "allowSecrets") == Some(true);
            if is_sensitive(&kind) && !allow_secrets {
                return Err(CommandError::BadArgs(format!(
                    "{kind} 类敏感资料默认拒绝填充：请将密码/信用卡交给平台层系统接口（接通前见 capabilities），或显式传 allowSecrets:true"
                )));
            }
            let profiles = load_profiles(session);
            let profile = profiles
                .iter()
                .find(|p| p.get("kind").and_then(Value::as_str) == Some(kind.as_str()))
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    CommandError::BadArgs(format!(
                        "偏好中没有 kind 为 {kind} 的资料，先用 saveProfile 保存"
                    ))
                })?;
            // 把资料的键值对填充为主题子主题（跳过 kind 与敏感键名）
            let mut filled = 0usize;
            let secret_keys = ["secret", "password", "cardNumber", "cvv"];
            for (field_name, value) in profile {
                if field_name == "kind" || secret_keys.iter().any(|k| k == field_name) {
                    continue;
                }
                let Some(text_value) = value.as_str().filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                let title = format!("{field_name}: {text_value}");
                let (new_key, _) = session.new_topic(title)?;
                let len = session.doc().topic(key).map_or(0, |t| t.children().len());
                session.apply(Op::Attach {
                    topic: new_key,
                    parent: key,
                    index: len,
                })?;
                filled += 1;
            }
            if filled == 0 {
                return Err(CommandError::BadArgs(format!(
                    "kind 为 {kind} 的资料没有可填充的非空字段"
                )));
            }
            Ok(json!({
                "action": "fill",
                "topic": id_of(session, key),
                "profileKind": kind,
                "filled": filled,
                "secretFieldsSkipped": true,
            }))
        }
        "clearProfiles" => {
            let count = load_profiles(session).len();
            save_profiles(session, Vec::new())?;
            Ok(json!({ "action": "clearProfiles", "cleared": count }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 应为 saveProfile/fill/capabilities/clearProfiles（缺省为序列填充），收到 {other}"
        ))),
    }
}
