# SSH Build 验证记录

2026-12-01 · Windows x64 技术验证 · 当前未达到原计划的双端验收门槛

## 已运行的检查

| 范围 | 结果 | 验证条件 |
|---|---|---|
| Rust 工作区 | 通过 | Windows MSVC，Rust 1.97.1，使用锁定依赖。核心测试覆盖主机及端口校验、主机信任变更拦截、回滚区上限与控制序列过滤。 |
| Windows x64 Release | 构建成功 | Win32 原生控件与 Rust 核心。本次 Schannel 开发目录共 7,358,117 字节，其中主 EXE 为 589,824 字节。该目录暂未打包成安装程序。 |
| Win32 界面 | 通过自动化 | 操作真实应用窗口，保存会话、确认 SSH 指纹、收取输出、发送中文并收到回显。验证配置中有指纹记录且没有测试密码。 |
| SSH | 通过回环互操作 | libssh2 1.11.1。验证密码握手、PTY 尺寸、UTF-8 输入输出、错误密码、拒绝首次信任及主机指纹变化时认证前拦截。 |
| SSH 本地转发 | 通过回环互操作 | 核对转发目的字段、收发字节和停止后释放端口。监听地址固定为 `127.0.0.1`。 |
| SFTP | 通过回环互操作 | 测试目录列表、新建目录、下载内容、上传后列表更新、下载时拒绝覆盖已有本地文件。 |
| FTP、显式 FTPS、隐式 FTPS | 通过回环互操作 | OpenSSL 版 libcurl。三个协议均验证目录、上传、下载和新建目录。两个 FTPS 模式还验证数据通道使用 TLS，并拒绝未知证书和不匹配的主机名。 |
| Win32 / Android 设计令牌 | 通过令牌和文字对比度检查 | 两端构建从同一 `DESIGN.md` 读取颜色。检查全部令牌引用及 7 组组件文字颜色，最低对比度 4.82:1。 |
| Kotlin/JNI | 通过 Windows JVM 验证 | Kotlin 2.0.21 编译 JNI 声明，调用 Rust 共享核心，验证配置保存、读取、输入校验与删除。 |

协议测试使用项目自带回环夹具。OpenSSH、vsftpd 和 ProFTPD 的异构服务器验收留待可用的 Linux 测试环境。

## 环境与实现差异

- 依赖源不可达时使用评审稿预留的 libssh2 适配器。本机 Windows 开发库是 WinCNG 构建，当前 SSH 实测使用 RSA-SHA2 和密码。Ed25519、ECDSA 和受口令保护的私钥须用目标发布构建验证。
- Windows 构建脚本保留 Schannel 默认配置。当前执行环境返回 `SEC_E_NO_CREDENTIALS`，现场改用 OpenSSL 完成 FTPS 回环验证。默认 Schannel 的 FTPS 互操作须在有正常 TLS 凭据的 Windows 环境复验。
- 本机 Android 构建工具链未就绪。GitHub Actions 已完成两种 ABI 的调试 APK 构建与对齐检查。Android 界面交互、SAF、生命周期、16 KB 真机和 TalkBack 验证待完成。
- Google `designmd` CLI 未命中离线缓存。结构、令牌引用及文字对比度采用项目验证脚本检查。

## 原计划的待完成项

| 里程碑 | 主要剩余验证及功能 |
|---|---|
| P0 技术验证 | Android 真机 Release 样件，Qt Quick 对照样件，正式协议服务器互操作与基准数据。 |
| P0 核心 | libvterm 全屏终端、Vim/tmux、IME 和粘贴验收、连接分组和搜索、SSH 标签连接复用到 SFTP、私钥格式覆盖及双端可安装包。 |
| P1 功能 | SQLite 迁移、系统安全存储和密钥管理、配置导入导出、跳板与代理、SSH 远端和动态转发、日志和命令历史/收藏/补全、持久传输队列、断点续传、目录同步及弱网恢复。 |
| P1 发布 | 生产签名、双端安装升级卸载、16 KB 对齐与双端实机载荷、品牌和无障碍检查、真实终端负载下的内存、包体、冷启动及滚动性能。 |

本次实测覆盖早期实现及指定回环场景。Windows 和 Android 的发版指标以评审稿第 4、5 节的规定场景为准。

## Android GitHub Actions 验证

2026-12-02 · 验证提交 `f56a98d` · [GitHub Actions 运行](https://github.com/zxymiku/ssh-build/actions/runs/46776304460)

- `:app:assembleDebug` 和 `:app:lintDebug` 通过。
- `arm64-v8a` 和 `x86_64` 均包含 Rust JNI、libssh2 和 libcurl。全部本机库通过 16 KB ELF 检查，APK 通过 ZIP 对齐检查。
- `apksigner` 验证调试签名通过。构建产物包含 `app-debug.apk` 和 `app-debug.apk.sha256`。 [下载构建产物](https://github.com/zxymiku/ssh-build/actions/runs/46776304460/artifacts/15556085154)
- 本地 YAML、Bash 和 APK 检查器测试通过。APK 检查器拒绝缺失本机库、错误 ABI、ELF 对齐不足及压缩的本机库。

本次验证覆盖 Android 调试构建。真机安装、交互和协议互操作留待后续验证。
