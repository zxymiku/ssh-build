use crate::Mode;
use libloading::Library;
use std::error::Error as _;

pub(crate) const SSH_DLL: &str = "libssh2-1.dll";
pub(crate) const FTP_DLL: &str = "libcurl-4.dll";
const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x100;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
const PACKAGE_HELP: &str =
    "请解压完整的 Windows 便携包，再运行解压目录中的 ssh-build-windows.exe。";

pub fn verify_windows_runtime(mode: Mode) -> Result<(), String> {
    let name = match mode {
        Mode::Terminal | Mode::Sftp => SSH_DLL,
        Mode::Ftp | Mode::ExplicitFtps | Mode::ImplicitFtps => FTP_DLL,
    };
    load(name).map(drop)
}

pub(crate) fn load(name: &str) -> Result<Library, String> {
    let path = std::env::current_exe()
        .map_err(|_| "无法确定程序目录。")?
        .with_file_name(name);
    match path.try_exists() {
        Ok(false) => return Err(format!("程序目录缺少 {name}。\n\n{PACKAGE_HELP}")),
        Err(error) => return Err(format!("无法检查 {name}：{error}。\n\n{PACKAGE_HELP}")),
        Ok(true) => {}
    }
    // Restrict DLL and dependency lookup to the packaged runtime and System32.
    unsafe {
        libloading::os::windows::Library::load_with_flags(
            path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map(Library::from)
    .map_err(|error| {
        let reason = error
            .source()
            .map_or_else(|| error.to_string(), ToString::to_string);
        format!("无法加载 {name} 或其依赖。\n{reason}\n\n{PACKAGE_HELP}")
    })
}
