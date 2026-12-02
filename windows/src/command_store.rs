use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use ssh_build_core::Settings;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

pub(crate) const MAX_LABEL: usize = 80;
pub(crate) const MAX_COMMAND: usize = 2048;
const MAX_ITEMS: usize = 64;
const MAX_SEALED_SIZE: usize = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Favorite {
    pub(crate) label: String,
    pub(crate) command: String,
}

impl Favorite {
    fn new(label: &str, command: &str) -> Result<Self, String> {
        let label = label.trim();
        if label.is_empty()
            || label.chars().count() > MAX_LABEL
            || label.chars().any(char::is_control)
        {
            return Err(format!("名称须为 1 到 {MAX_LABEL} 个可显示字符。"));
        }
        if command.trim().is_empty()
            || command.len() > MAX_COMMAND
            || command.chars().any(char::is_control)
        {
            return Err(format!("命令须是非空单行文本，最多 {MAX_COMMAND} 字节。"));
        }
        Ok(Self {
            label: label.into(),
            command: command.into(),
        })
    }
}

pub(crate) struct Store {
    path: PathBuf,
    sealed: Option<String>,
    pub(crate) entries: Vec<Favorite>,
}

impl Store {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let sealed = Settings::open(path)
            .map_err(|error| format!("无法读取命令收藏：{error}"))?
            .windows_favorite_commands;
        let entries = match &sealed {
            Some(sealed) => unseal(sealed)?,
            None => presets(),
        };
        Ok(Self {
            path: path.into(),
            sealed,
            entries,
        })
    }

    pub(crate) fn save(
        &mut self,
        index: Option<usize>,
        label: &str,
        command: &str,
    ) -> Result<usize, String> {
        let item = Favorite::new(label, command)?;
        let mut entries = self.entries.clone();
        let index = if let Some(index) = index {
            let previous = entries.get_mut(index).ok_or("所选命令已不存在。")?;
            *previous = item;
            index
        } else {
            if entries.len() == MAX_ITEMS {
                return Err(format!("最多可保存 {MAX_ITEMS} 条命令。"));
            }
            entries.push(item);
            entries.len() - 1
        };
        self.persist(entries)?;
        Ok(index)
    }

    pub(crate) fn remove(&mut self, index: usize) -> Result<(), String> {
        let mut entries = self.entries.clone();
        if index >= entries.len() {
            return Err("所选命令已不存在。".into());
        }
        entries.remove(index);
        self.persist(entries)
    }

    fn persist(&mut self, entries: Vec<Favorite>) -> Result<(), String> {
        let next = seal(&entries)?;
        Settings::update(&self.path, |settings| {
            if settings.windows_favorite_commands != self.sealed {
                return Err(io::Error::other(
                    "收藏已在另一个窗口修改，请重新打开常用命令。",
                ));
            }
            settings.windows_favorite_commands = Some(next.clone());
            Ok(())
        })
        .map_err(|error| format!("无法保存命令收藏：{error}"))?;
        self.sealed = Some(next);
        self.entries = entries;
        Ok(())
    }
}

fn presets() -> Vec<Favorite> {
    [
        ("当前目录", "pwd"),
        ("查看文件", "ls -lah"),
        ("磁盘用量", "df -h"),
        ("系统运行时间", "uptime"),
        ("查看内存", "free -h"),
        ("Git 工作区状态", "git status"),
    ]
    .into_iter()
    .map(|(label, command)| Favorite {
        label: label.into(),
        command: command.into(),
    })
    .collect()
}

pub(crate) fn matches(entries: &[Favorite], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut matches: Vec<(bool, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let label = entry.label.to_lowercase();
            let command = entry.command.to_lowercase();
            tokens
                .iter()
                .all(|token| label.contains(token) || command.contains(token))
                .then(|| {
                    (
                        !(label.starts_with(&query) || command.starts_with(&query)),
                        index,
                    )
                })
        })
        .collect();
    matches.sort_unstable();
    matches.into_iter().map(|(_, index)| index).collect()
}

fn seal(entries: &[Favorite]) -> Result<String, String> {
    let data = Zeroizing::new(serde_json::to_vec(entries).map_err(|_| "无法编码命令收藏。")?);
    Ok(STANDARD.encode(protect(&data, true)?))
}

fn unseal(sealed: &str) -> Result<Vec<Favorite>, String> {
    if sealed.len() > MAX_SEALED_SIZE {
        return Err("命令收藏数据过大。".into());
    }
    let blob = STANDARD.decode(sealed).map_err(|_| "命令收藏格式无效。")?;
    let data = protect(&blob, false)?;
    let entries: Vec<Favorite> = serde_json::from_slice(&data).map_err(|_| "命令收藏内容无效。")?;
    if entries.len() > MAX_ITEMS {
        return Err("命令收藏数量超出限制。".into());
    }
    entries
        .into_iter()
        .map(|item| Favorite::new(&item.label, &item.command))
        .collect()
}

fn protect(input: &[u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into().map_err(|_| "命令数据过大。")?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(format!(
            "Windows 无法{}命令收藏：{}",
            if encrypt { "加密" } else { "解密" },
            io::Error::last_os_error()
        ));
    }
    // DPAPI owns this allocation until LocalFree. Copy the data before releasing it.
    let bytes = unsafe {
        let raw = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(raw.to_vec());
        if !encrypt {
            raw.zeroize();
        }
        LocalFree(output.pbData.cast());
        result
    };
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_match_labels_and_commands() {
        let items = [
            Favorite::new("分支状态", "git status").unwrap(),
            Favorite::new("状态", "systemctl status").unwrap(),
            Favorite::new("分支", "git branch").unwrap(),
        ];
        assert_eq!(matches(&items, "git sta"), [0]);
        assert_eq!(matches(&items, "分支"), [0, 2]);
        assert!(matches(&items, "不存在").is_empty());
        assert!(Favorite::new("示例", "pwd\rwhoami").is_err());
        assert!(Favorite::new("示例", "pwd\x1b").is_err());
    }

    #[test]
    fn dpapi_protects_favorites_for_the_current_user() {
        let expected = vec![Favorite::new("收藏测试", "printf test-favorite-marker").unwrap()];
        let sealed = seal(&expected).unwrap();
        let ciphertext = STANDARD.decode(&sealed).unwrap();
        assert!(
            !ciphertext
                .windows(b"test-favorite-marker".len())
                .any(|word| word == b"test-favorite-marker")
        );
        assert_eq!(unseal(&sealed).unwrap(), expected);
        assert!(unseal("malformed").is_err());
        assert!(unseal(&seal(&[]).unwrap()).unwrap().is_empty());
    }
}
