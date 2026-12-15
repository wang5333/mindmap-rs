use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 安全写文件：先写到同目录的临时文件并落盘，读回核对无误后再替换目标。
/// 任何一步失败，目标位置上原有的文件都保持不变。
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = temp_path(path)?;
    let result = write_and_swap(&temp, path, bytes);
    if result.is_err() {
        // 清理失败不影响结论：目标文件没有被动过。
        let _ = fs::remove_file(&temp);
    }
    result
}

fn write_and_swap(temp: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if fs::read(temp)? != bytes {
        return Err(io::Error::other("临时文件读回后与写入内容不一致"));
    }
    fs::rename(temp, path)?;
    // 让目录项的变更也落盘。Windows 不支持打开目录，失败不算错。
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
        && let Ok(handle) = fs::File::open(dir)
    {
        let _ = handle.sync_all();
    }
    Ok(())
}

fn temp_path(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "保存路径没有文件名"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.{stamp}.tmp", std::process::id()));
    Ok(path.with_file_name(temp_name))
}
