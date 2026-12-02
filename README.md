# SSH Build

Windows 和 Android 的原生 Linux 远程管理客户端。项目以 [评审计划](docs/Linux-Remote-Client-Design.md) 为验收依据。界面设计采用 Google Stitch DESIGN.md 格式。[Android 设计规范](android/DESIGN.md) · [Windows 设计规范](DESIGN.md) · [格式说明](https://github.com/google-labs-code/design.md)

当前是技术验证版本。Windows 已构建并运行，Android 调试 APK 已通过 GitHub Actions 编译和打包验证，真机运行验证待完成。实测条件与未完成项记录在 [验证记录](docs/verification.md)。

[下载 Android 预览版 APK 和校验文件](https://github.com/zxymiku/ssh-build/releases/tag/v0.1.0-android-preview.1)

## Windows 构建

Windows 将连接表单和已保存的主机放在侧栏。终端和远端文件共用右侧工作区，可在其中切换会话。

需要 Windows 11 x64、Rust 1.97.1 和 MSVC。开发验证用的 libssh2/libcurl 可从已安装的 Git for Windows `mingw64/bin` 目录读取。

```powershell
.\scripts\build-windows.ps1 -RuntimeBin 'C:\Program Files\Git\mingw64\bin'
```

构建会输出 `target/ssh-build-windows-x64.zip`，内含 EXE 和配套 DLL。请完整解压后运行其中的 `ssh-build-windows.exe`。也可以从 `target/windows-preview` 直接运行。脚本默认选用 Schannel。需在测试环境使用 OpenSSL 时传递 `-TlsBackend OpenSSL`，输出位于 `target/windows-preview-openssl`。FTPS 检查证书链和主机名。Windows 界面可在连接表单中指定本次 FTPS 会话使用的 CA 文件。源码包提供构建脚本，第三方二进制由本机安装目录提供。

## Android 构建

需要 JDK 17 或 21、Gradle 8.9、Android API 35、NDK 28.0.13004108，以及已安装的 `aarch64-linux-android` 和 `x86_64-linux-android` Rust 目标。两种 ABI 均须提供 libssh2、libcurl/OpenSSL 和所需的本机依赖，以及 CA 证书包。

```powershell
.\scripts\build-android.ps1 -AndroidSdk C:\Android\Sdk -Jdk C:\Java\jdk-21 `
  -Gradle C:\Gradle\gradle-8.9\bin\gradle.bat -NativeRuntimes C:\Android\ssh-runtime `
  -CaBundle C:\Android\ca-bundle.pem
```

`NativeRuntimes` 下使用 `arm64-v8a` 和 `x86_64` 子目录。脚本检查 APK 待打包的 ELF 文件的 LOAD 段对齐。默认构建 Debug APK。正式签名和 APK 对齐复核需要发布环境和实机。

### GitHub Actions

`Android build` 会在 `main` 推送、面向 `main` 的拉取请求和手动运行时构建。Ubuntu runner 安装固定版本的 Android SDK、NDK、Gradle 和 Rust，从上游源码编译两个 ABI 的 libssh2、libcurl 及 JNI，并按 `android/DESIGN.md` 生成 Android 颜色资源。

通过后可在运行详情页下载 `ssh-build-android-debug`，内含调试签名 APK 和 SHA-256。工作流检查 Android Lint、APK 签名、两种 ABI 的本机库、16 KB ELF 与 ZIP 对齐以及 FTPS CA 证书包。真机安装和远程协议互操作另行验收。

[查看 Android 构建和调试 APK](https://github.com/zxymiku/ssh-build/actions/workflows/android.yml)

从尚未建立远端的工作区首次发布时，可在已登录 GitHub CLI 的 PowerShell 运行 `.\scripts\publish-android-ci.ps1`。脚本创建当前账号下的私有 `ssh-build` 仓库，推送 `main`，并等待该提交的 Android 工作流完成。

## 当前操作

- 选择协议，填写主机、端口、用户名和鉴权信息。首次 SSH 或 SFTP 连接时核对 SHA-256 指纹。主机指纹变化会中止连接。
- 保存连接时只写入主机、端口、协议和用户名。SSH 支持为本次会话读取私钥及口令，实际受所用 libssh2 加密后端限制。
- Windows 的 SSH 终端使用 Tab 或工具栏上的“Tab 补全”请求远端 Shell 补全命令、参数和路径。方向键与 Ctrl+R 也交给远端 Shell 处理历史。
- “常用命令”或 Ctrl+Shift+P 打开可搜索的收藏，可以新增、编辑和删除。选中后填入当前终端，待按 Enter 执行。收藏由 Windows 当前用户的 DPAPI 加密。
- Windows 的 SSH 终端在连接后直接接收键盘输入。支持方向键、Ctrl+C、ANSI 颜色、全屏应用切换、滚动回看，以及 Ctrl+Shift+C / Ctrl+Shift+V 复制与粘贴。Android 使用行式命令栏。通过“SSH 本地转发”将回环地址上的端口转发到 SSH 服务器可访问的目标。输入本地端口 `0` 可分配可用端口。
- 文件会话可浏览路径、新建目录、上传和下载。上传通过临时文件提交。FTP/FTPS 上传前确认覆盖风险，Windows 下载要求文件系统支持硬链接，且目标文件尚未存在。FTP 连接前会询问是否允许明文。

## 验证命令

本机协议夹具仅监听 `127.0.0.1`，需要 Python `cryptography`。设计检查需要 PyYAML。

```powershell
cargo test --locked --workspace
python tests/check_design.py
.\scripts\verify-windows.ps1 -LibSsh2Directory 'C:\Program Files\Git\mingw64\bin'
.\scripts\verify-ftp.ps1 -RuntimeBin 'C:\Program Files\Git\mingw64\bin' -TlsBackend OpenSSL
.\scripts\verify-ui.ps1 -RuntimeBin 'C:\Program Files\Git\mingw64\bin'
```
