use crate::{CommandError, Session, store};
use serde_json::{Map, Value};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_SIZE: usize = 64 * 1024;

/// 未绑定路径时只保存在会话内。
#[derive(Clone, Debug, Default)]
pub(crate) struct Preferences {
    path: Option<PathBuf>,
    data: Map<String, Value>,
}

/// 从指定路径读取偏好设置文件。
/// 文件不存在时返回空 Map；超过 65536 字节时返回错误；
/// 反序列化失败时返回错误，绝不忽略坏配置。
fn read(path: &Path) -> Result<Map<String, Value>, CommandError> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Map::new());
        }
        Err(e) => return Err(e.into()),
    };

    let mut buf = Vec::new();
    file.take(MAX_SIZE as u64 + 1).read_to_end(&mut buf)?;

    if buf.len() > MAX_SIZE {
        return Err(CommandError::Io("偏好设置文件超过 65536 字节".to_string()));
    }

    let map: Map<String, Value> =
        serde_json::from_slice(&buf).map_err(|e| CommandError::Io(e.to_string()))?;
    Ok(map)
}

impl Session {
    /// 绑定桌面配置路径。读取失败时保留现有偏好，后续保存仍须先读回原文件。
    pub fn load_preferences(&mut self, path: PathBuf) -> Result<(), CommandError> {
        let data = read(&path);
        self.prefs.path = Some(path);
        self.prefs.data = data?;
        self.apply_default_zoom();
        Ok(())
    }

    pub fn always_guideline(&self) -> bool {
        self.prefs
            .data
            .get("guideline")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn show_guideline(&self) -> bool {
        self.always_guideline() || self.view().smart_guideline
    }

    /// 读取 addTopicButton 偏好值，默认 true。
    pub fn add_topic_button(&self) -> bool {
        self.prefs
            .data
            .get("addTopicButton")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    pub(crate) fn preference(&self, key: &str) -> Option<&Value> {
        self.prefs.data.get(key)
    }

    /// 只读读取偏好键值（L6 桌面按键分派 hook 需要读取自定义快捷键映射）。
    pub fn preference_value(&self, key: &str) -> Option<&Value> {
        self.prefs.data.get(key)
    }

    pub(crate) fn prefs_dir(&self) -> Option<PathBuf> {
        self.prefs
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    /// 设置单个偏好键值。
    /// 绑定路径时先重新读取文件合并其它键再插入新键，
    /// 序列化后检查长度限制，创建父目录并原子写入，
    /// 全部成功才替换内存数据，失败时原内存不变。
    pub(crate) fn set_preference(&mut self, key: &str, value: Value) -> Result<(), CommandError> {
        let mut new_map = match &self.prefs.path {
            Some(path) => read(path)?,
            None => self.prefs.data.clone(),
        };
        new_map.insert(key.to_owned(), value);

        if let Some(path) = &self.prefs.path {
            let bytes =
                serde_json::to_vec(&new_map).map_err(|e| CommandError::Io(e.to_string()))?;
            if bytes.len() > MAX_SIZE {
                return Err(CommandError::Io(
                    "序列化后偏好设置超过 65536 字节".to_string(),
                ));
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            store::write_atomic(path, &bytes)?;
        }

        self.prefs.data = new_map;
        Ok(())
    }
}

impl Session {
    pub const DEFAULT_ZOOMS: [usize; 7] = [50, 80, 100, 120, 150, 200, 300];

    pub fn default_zoom(&self) -> usize {
        self.prefs
            .data
            .get("defaultZoom")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .filter(|v| Self::DEFAULT_ZOOMS.contains(v))
            .unwrap_or(100)
    }

    pub(crate) fn apply_default_zoom(&mut self) {
        let z = self.default_zoom();
        self.zoom = z as f64 / 100.0;
    }
}

impl Session {
    /// 外观模式合法值列表，供读取与写入共享
    pub(crate) const APPEARANCES: [&'static str; 3] = ["auto", "default", "dark"];

    /// 返回当前外观模式字符串。
    /// "auto" 跟随系统，"default" 浅色，"dark" 深色。
    /// 坏值或空缺回退 "auto"。
    pub fn appearance(&self) -> &str {
        self.prefs
            .data
            .get("appearance")
            .and_then(Value::as_str)
            .filter(|v| Self::APPEARANCES.contains(v))
            .unwrap_or("auto")
    }
}

impl Session {
    pub(crate) const FLOATING_MODES: [&'static str; 3] = ["always", "reclick", "never"];

    pub fn floating_toolbar_mode(&self) -> &str {
        self.prefs
            .data
            .get("floatingToolbar")
            .and_then(Value::as_str)
            .filter(|m| Self::FLOATING_MODES.contains(m))
            .unwrap_or("always")
    }
}
