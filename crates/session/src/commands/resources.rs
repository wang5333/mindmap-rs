//! 包内资源只按条目名读取。磁盘目标始终由调用者给出。
use super::{Args, CommandError, Session, flag, required_topic, text, write_export};
use mm_model::Topic;
use serde_json::{Value, json};
use std::path::Path;

fn resource_entry(url: &str) -> Option<&str> {
    let name = url.strip_prefix("xap:resources/")?;
    if matches!(name, "" | "." | "..")
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return None;
    }
    url.strip_prefix("xap:")
}

pub fn attachment_entry(topic: &Topic) -> Option<&str> {
    resource_entry(topic.extra.get("href")?.as_str()?)
}

pub(super) fn save_attachment(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, attachment_entry, "附件")
}

fn export(
    session: &Session,
    args: &Args,
    entry: fn(&Topic) -> Option<&str>,
    kind: &str,
) -> Result<Value, CommandError> {
    if let crate::Access::ReadOnly(reason) = session.access() {
        return Err(CommandError::ReadOnly(reason.clone()));
    }
    let key = required_topic(session, args, "topic")?;
    let name = session
        .doc()
        .topic(key)
        .and_then(entry)
        .ok_or_else(|| CommandError::BadArgs(format!("该主题没有可另存的包内{kind}")))?;
    let path = Path::new(text(args, "path").unwrap_or_default());
    let overwrite = flag(args, "overwrite") == Some(true);
    if path.try_exists()? {
        if !overwrite {
            return Err(CommandError::BadArgs(format!(
                "{} 已存在，确认后可设置 overwrite 为 true",
                path.display()
            )));
        }
        if let Some(source) = session.path()
            && source.canonicalize()? == path.canonicalize()?
        {
            return Err(CommandError::BadArgs("不能用资源覆盖当前导图".into()));
        }
    }
    let bytes = session
        .package()
        .entry_bytes(name)?
        .ok_or_else(|| CommandError::BadArgs(format!("包内缺少{kind}条目 {name}")))?;
    write_export(path, &bytes, overwrite)?;
    Ok(json!({"path":path.display().to_string(),"entry":name,"bytes":bytes.len()}))
}

pub fn topic_image_entry(topic: &Topic) -> Option<&str> {
    let image = topic.extra.get("image")?;
    if image.get("isMathJaxImage").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    resource_entry(image.get("src")?.as_str()?)
}

pub fn equation_image_entry(topic: &Topic) -> Option<&str> {
    let image = topic.extra.get("image")?;
    if image.get("isMathJaxImage").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    resource_entry(image.get("src")?.as_str()?)
}

pub(super) fn save_topic_image(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, topic_image_entry, "图片")
}

pub fn audio_note_entry(topic: &Topic) -> Option<&str> {
    let exts = topic.extra.get("extensions")?.as_array()?;
    let ext = exts
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.audionotes"))?;
    let refs = ext.get("resourceRefs")?.as_array()?;
    resource_entry(refs.first()?.as_str()?)
}

pub(super) fn save_equation(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, equation_image_entry, "方程图片")
}

pub(super) fn save_audio(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    export(session, args, audio_note_entry, "语音备注")
}

pub(super) fn preview(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let name = session
        .doc()
        .topic(key)
        .and_then(topic_image_entry)
        .ok_or_else(|| CommandError::BadArgs("主题无图片资源".into()))?;
    let bytes = session
        .package()
        .entry_bytes(name)?
        .ok_or_else(|| CommandError::BadArgs("包内找不到图片资源".into()))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(CommandError::BadArgs("图片超过 8 MiB".into()));
    }
    let mime = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 13, 10, 26, 10]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        return Err(CommandError::BadArgs("仅支持 PNG / JPEG".into()));
    };
    let b64 = mm_export::base64(&bytes);
    Ok(json!({
        "entry": name,
        "dataUrl": format!("data:{};base64,{}", mime, b64),
    }))
}
