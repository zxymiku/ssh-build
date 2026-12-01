# Linux 远程管理客户端设计评审稿

2026-12-01 · v0.1 · 待评审

## 1. 功能矩阵

**必须**为双端 v1.0 发版门槛。**应该**进入 v1.0 排期，若需调整，须在评审时明确。**可选**排在 v1.0 之后。P0 为首个双端可安装版本，P1 为 v1.0，P2 为后续增强。

| 功能域 | 功能 | 优先级 | 双端验收口径 |
|---|---|---|---|
| 连接 | SSH、独立 SFTP、FTP、显式 FTPS、隐式 FTPS | 必须 · P0 | 各用真实服务端走通。SSH 会话可打开同主机 SFTP，可独立保存 SFTP 配置。 |
| 连接 | 快速连接、保存、编辑、分组、搜索 | 必须 · P0 | 输入主机、协议和认证方式可直连，保存后可按名称、地址和标签查找。 |
| 连接 | 多标签、多主机、多会话 | 必须 · P0 | 一台主机可开多个终端，切换标签保留各自终端、目录和连接状态。 |
| 连接 | 会话导入、导出 | 必须 · P1 | 两端可互导带版本号的 JSON，支持预览和重复项处理，凭据重新绑定。 |
| 连接 | OpenSSH 配置、PuTTY 会话、常用主机收藏 | 应该 · P1 | 支持 OpenSSH 常见静态字段和 Windows PuTTY 会话；导入前列出可转换项，导入过程不执行配置中的命令。 |
| 终端 | PTY、全屏程序、窗口自适应、中文输入 | 必须 · P0 | 可用 Vim、top 和 tmux，窗口拖动、软键盘弹出和旋转后远端尺寸正确。 |
| 终端 | 选择、复制、粘贴、滚动缓冲 | 必须 · P0 | 支持触摸选择、桌面快捷键、bracketed paste；多行粘贴可预览，滚动区有容量上限。 |
| 终端 | 编码、TERM、字体、键盘 | 必须 · P1 | UTF-8 在 P0 可用。P1 增加 GB18030、终端类型设置、Android Ctrl/Esc/Tab/方向键工具栏及实体键盘。 |
| 终端 | 保活、断线重连、会话恢复 | 必须 · P1 | 断线状态可见，支持手动和可配置自动重连。恢复标签和队列时展示真实连接状态。 |
| 终端 | 会话日志、回滚区搜索 | 必须 · P1（日志）；应该 · P1（搜索） | 日志默认关闭，启用后加密保存并可回看；支持设置容量和保留期。 |
| 认证 | 密码、SSH 私钥、口令保护的密钥、主机指纹 | 必须 · P0 | 实测密码和 OpenSSH Ed25519、RSA-SHA2、ECDSA 密钥，覆盖错误认证、首次信任及主机密钥变化。 |
| 认证 | 密钥管理、安全存储 | 必须 · P1 | P0 的保存凭据即需加密。P1 支持生成 Ed25519、导入、查看指纹、复制公钥、重绑会话和删除密钥。 |
| 认证 | 弹窗式交互认证、代理、跳板 | 必须 · P1 | 验证 keyboard-interactive（含测试 OTP）、HTTP CONNECT、SOCKS5、SSH 单跳。链式多跳列为应该。FTPS 代理须同时验证控制和数据连接。 |
| 认证 | PPK、已知主机导入 | 应该 · P1 | 优先支持常用加密 PPK；如果兼容性验证未通过，界面提示使用 PuTTYgen 转换。 |
| 文件 | 本地／远端浏览、路径直达、新建目录、上传、下载 | 必须 · P0 | 可选本地文件和目录；大小、时间、类型等元数据按服务端能力展示。Android 使用系统文件选择器。 |
| 文件 | 重命名、删除、权限查看与修改 | 必须 · P1 | SFTP 支持 POSIX 权限。FTP/FTPS 按服务端返回展示权限，有 SITE CHMOD 时可修改。递归删除有范围预览及确认。 |
| 文件 | 队列、进度、暂停、取消、重试、断点续传 | 必须 · P1 | 跨重启保留队列。单文件展示字节数、状态和速度。续传须验证源和临时件，能力不足时提供整文件重传。 |
| 文件 | 目录同步 | 必须 · P1 | 支持本地到远端、远端到本地两个单向模式；预览复制、覆盖、跳过和删除，默认保留目标多余文件。 |
| 文件 | 冲突比较、拖放、目录书签 | 应该 · P1 | 冲突支持跳过、覆盖、另存，便于对比时间和大小；Windows 拖放，Android 分享或系统文件选择。 |
| 转发 | SSH 本地、远端、动态 SOCKS5 转发 | 必须 · P1 | 本地转发先在 P0 实现；P1 验证三种类型、监听冲突、停止清理及服务器拒绝。默认监听回环地址。 |
| 命令 | 历史、收藏、分组、一键发送 | 必须 · P1 | 终端直接收发 shell 历史按键。应用命令栏可浏览启用后保存的历史，可把收藏发送至当前 SSH 标签。 |
| 命令 | 历史、收藏、路径／文件名补全 | 必须 · P1 | 历史和收藏在本地过滤，路径补全通过 SFTP 枚举目录，支持空格、引号、中文、取消和超时。 |
| 命令 | 远程 shell 上下文补全 | 应该 · P1（原生 Tab）；可选 · P2（候选菜单） | 原生 Tab 由远端 shell 和其配置处理。P2 再评估显式启用的 Bash/Zsh 集成。 |
| 恢复 | 弱网、休眠、移动网络切换、进程意外退出 | 必须 · P1 | 能恢复队列和标签布局，已进入远端 shell 的命令不会自动再次发送。 |
| 系统交互 | 快捷键、深浅主题、可访问性 | 应该 · P1 | Windows 键盘可访问主要流程，Android 支持 TalkBack 操作会话列表、传输控制和工具栏。 |
| 长尾 · 文件 | SCP、FTP 主动模式、双向同步、远程编辑、校验哈希 | 可选 · P2 第一批 | 优先双向同步和远程编辑。FTP 主动模式、哈希、SCP 单独做互操作验证。 |
| 长尾 · SSH | Agent／Pageant、Agent 转发、SSH 证书、FIDO2、GSSAPI | 可选 · P2 第一批 | 优先 Windows Agent 和 SSH 证书；Agent 转发作为独立授权。 |
| 长尾 · 终端 | 分屏、广播、触发器、标签额外布局、Zmodem、Sixel、Kitty 键盘／图形 | 可选 · P2 后续 | 分屏先于广播；广播需明确显示目标，避免将命令误发给多个主机。 |
| 长尾 · 扩展 | Mosh、X11 转发、串口、Telnet、RDP/VNC、本地 shell、AWS 等主机导入 | 可选 · P2 后续 | Mosh 和 X11 分别评估，按平台可行性立项。 |
| 长尾 · 数据 | 加密配置备份、跨设备同步、团队共享、剪贴板跨端 | 可选 · P2 后续 | 优先离线加密备份。跨设备和团队功能须另审密钥与信任模型。 |

### 对标依据

| 对标产品 | 纳入本项目的常用动作 | 后续评估的能力 |
|---|---|---|
| PuTTY / PSFTP | 会话配置、日志、编码与终端类型、主机指纹、SSH 代理／转发、SFTP 文件操作 | Pageant、PuTTY 密钥格式兼容、串口。依据 S1。 |
| MobaXterm | 多标签、SSH 网关、SSH 附带 SFTP 浏览、FTP 会话、快捷宏、隧道 | X11、Mosh、分屏、广播、远程编辑。依据 S2。 |
| Termius | 主机和分组、SFTP、转发、命令收藏、命令与路径提示 | 跨设备同步、团队共享。依据 S3。 |
| JuiceSSH | Android 终端、触摸与实体键盘、身份、片段与端口转发 | Mosh。采用历史商店说明存档，当前官方页面可用性未核实。依据 S4。 |
| WinSCP | 补充文件管理对标，覆盖 SFTP/FTP 续传、目录同步和同步预览 | 双向同步、远程编辑扩展。依据 S5。 |

## 2. 技术选型

推荐 **Rust 共享核心 + Windows Win32 + Android Kotlin Views**。协议、终端状态、加密封装、队列和同步规则复用，窗口和系统集成由各端实现。原生界面避免分发浏览器渲染进程，Windows 使用系统 API，Android 使用系统 ART。Rust 通过 Tokio 限量启用 I/O、计时和同步功能，启动阶段延后创建协议运行时。JNI 用粗粒度接口批量传递可见区域差异和列表变更，文件数据在核心中流式处理。

| 候选 | 收益 | 成本与取舍 |
|---|---|---|
| Rust + Win32 / Kotlin Views（推荐） | 保留原生输入、无障碍、文件权限和系统凭据；网络并发及错误处理可复用 | 两套界面，需维护 JNI 与终端绘制。依赖全量原型验证后锁版本。 |
| C++ 核心 + libssh2 + 同样的原生 UI | 可复用成熟 C 协议库，原生界面和包体控制类似 | 应用层需维护更多并发、内存与资源生命周期。若 Rust SSH 互操作或包体指标未通过，优先评估以 libssh2 置换 SSH 适配器，保留上层接口。依据 S6。 |
| C++ / Qt 6 Quick | 可共享更多界面代码 | 两端需部署 Qt 运行库及平台插件，Android 仍有系统集成。总包体、空闲内存和启动性能须以实测比较。依据 S7。 |

P0 在同设备上构建 **推荐栈与 Qt Quick 两个 Release 样件**。样件各提供会话列表、一个可滚动终端、同一个真实 SSH 回显场景与等量输出，尽量共享终端内核和测试负载。分别报告最小包、样件包、冷启动、空闲内存、滚动帧耗时；注明编译器、架构、渲染后端与符号/压缩设置。报告用实测比较，当前预算不计作结果。Qt 样件仅用于选型成本核对。

| 组件 | 方案 |
|---|---|
| SSH／SFTP | russh + russh-sftp。SSH 支持从异步流接入，HTTP／SOCKS 代理或跳板先建立传输流；跳板与目标分别校验主机密钥。SFTP 大目录按协议请求分批读取。两端实测加密后端、私钥格式、rekey、PTY、转发和旧服务器协商。依据 S8。 |
| FTP／FTPS | 精简构建 libcurl，以 multi 接口进队列；启用所需 FTP、FTPS 和代理传输能力，配置允许的协议和流向。Windows 使用 Schannel 及系统证书库；Android 采用受维护的 OpenSSL 构建，随版本发布 Mozilla CA 包，支持会话级私有 CA。验证服务器证书链与主机名。依据 S9。 |
| 终端 | libvterm 上游 C99 内核，Rust 管理编码、选择、回滚缓冲和输入，双端原生绘制。首个构建关口验证中日韩宽字符、组合字符、滚动、重绘和功能键。依据 S10。 |
| 数据 | SQLite 保存版本化会话、分组、队列、非密钥信任记录；凭据和敏感内容用加密记录。数据库事务提交传输状态、版本迁移和最终发布记录。 |
| 管理与发布 | 锁定 Rust、MSVC、JDK、Gradle、SDK/NDK 和本机库版本，发布产物输出依赖清单、校验值与签名状态；CI 暴露依赖更新和构建差异。 |

## 3. 模块架构与双端落地

~~~mermaid
flowchart TD
  W["Windows 原生界面"] --> A["应用接口"]
  D["Android 原生界面"] --> J["JNI 边界"]
  J --> A
  A --> S["会话与信任管理"]
  A --> T["终端与命令"]
  A --> Q["队列与目录同步"]
  S --> P["SSH、SFTP、FTP、FTPS"]
  T --> P
  Q --> P
  S --> O["系统存储与凭据适配"]
  T --> O
  Q --> O
~~~

- **会话和传输。** 每个终端独立 PTY。同一会话可复用 SSH 传输连接的不同通道，滑动窗口、传输并发和流量压力有上限。默认全局 2 个传输、每主机 1 个，单任务流式缓冲初始上限 1 MiB。终端事件优先处理。目录分批、界面列表虚拟化；单终端回滚默认 5,000 行且最多 4 MiB，另设共享总上限。
- **终端和命令。** 大小变化合并后发送 SSH window-change，方向键与功能键读取终端模式。命令栏历史只采集从该栏发送、且用户启用历史的内容；直接终端按键仍由远端 shell 处理。路径候选使用用户选定的远端目录或明确输入的路径，通过会话对应的 SFTP 查询，支持查询预算、缓存、超时及取消。对 Bash/Zsh 等已验证 shell 进行引号转义，其他 shell 可选择插入后手动编辑。密码提示由专用输入框处理。
- **弱网。** 为连接、握手、读写空闲设置独立超时。保活和允许的重连使用退避与抖动，支持随时取消。认证失败、信任变化和授权失效进入等待处理。普通 SSH 重新连接会新建 shell；继续原远端工作可使用服务器已有的 tmux 或 screen。
- **Windows。** 基线 Windows 11 x64。Win32 控件和 DirectWrite 渲染终端，接入系统输入法、剪贴板、文件对话框、键盘、DPI 与窗口事件。凭据用当前用户 DPAPI 保护。构建每用户安装 EXE，标准账户安装和运行，无常驻服务。Windows 10 22H2 兼容测试、ARM64 构建列为应该，兼容结果单列。依据 S11。
- **Android。** 基线 Android 10（API 29）及以上，首发真机 APK 为 arm64-v8a，另出 x86_64 测试 APK。Kotlin Views 管窗口和输入法，Canvas 绘制终端，保留横竖屏与进程重建状态。NDK r28 或较新固定版本，验证所有本机库的 16 KB 页面兼容。文件访问通过 SAF，记录可持久 URI 授权，兼容不可 seek 的提供器。依据 S12。
- **Android 后台。** 仅在用户主动传输期间使用相应的后台 API。优先验证 API 34 起的用户发起传输任务，可用时采用；低版本从可见界面启动带进度和取消的前台传输服务。系统超时、回收或后台限制触发时保存断点并更新状态；恢复需要有效的存储授权和凭据。SSH 终端前台优先，挂起策略由会话设置决定。依据 S13。

### 文件传输与目录同步

| 行为 | SFTP | FTP／FTPS |
|---|---|---|
| 目录浏览 | 使用结构化属性和分批读取；符号链接按链接展示 | 优先 MLSD，兼容经验证的 LIST 格式；无法可靠解析的字段显示未知 |
| 权限 | 读取和设置服务器支持的 POSIX mode | 仅显示真实返回的权限；设置依赖 SITE CHMOD，与远端 ACL 或有效权限区分 |
| 续传 | 以文件偏移读取或写入对应任务的临时文件 | 二进制模式根据服务端支持使用下载 REST；上传仅对已验证的临时文件，确认远端长度和追加能力后续传 |
| 提交与冲突 | 同目录临时件，验证后提交；原子替换取决于服务端扩展 | 同目录临时件，完成后 RNFR/RNTO；能力不足时保留原件并请求处理冲突 |
| 同步 | 对比源／目标快照，以预览生成单向执行计划 | 同样支持预览；时间戳不可靠时要求选规则或人工确认，不凭猜测覆盖 |

队列状态与检查点成功落盘后显示可恢复。任务记录源、目标、端点身份、长度和可用的修改标识；重新连接时复核源文件和临时件，目标变更则暂停。崩溃发生在重命名与提交之间时，恢复先检查最终文件与临时件，避免重复追加或覆盖。同一目标路径的写入串行，目录显示名与协议路径分开保存；无法无损识别的文件名先标记并阻止破坏性操作。Android 文档提供器不支持寻址或可靠重命名时，按空间限额使用应用私有临时件或将该任务标为整文件重传。同步默认跳过符号链接及越过根目录的路径，删除是预览后的独立确认。依据 S5、S8、S9。

### 安全边界

- **信任。** SSH 第一次连接展示 SHA-256 指纹，由用户核对并选择信任；记录以主机和端口区分。指纹变化在认证前拦截。FTPS 强制控制、数据连接都启用 TLS；缺失或错误证书中断连接，私有 CA 可按连接导入。普通 FTP 每个配置须显式允许，并标记为明文；FTPS 失败时始终保持失败状态。FTP 默认 EPSV/PASV，忽略 PASV 响应里的替代 IP。
- **凭据。** 密码保存由用户主动启用。Windows 用当前用户 DPAPI，Android 用 Keystore AES-GCM。私钥、密钥口令、代理凭据、命令收藏、启用后的历史和日志均加密。大日志按块加密，设置总容量和保留期；记录来自终端会话的可见输出，身份验证输入、原始按键和原始协议流不进入日志。崩溃诊断只带脱敏状态与错误码。加密记录与敏感目录排除 Android 云备份及设备迁移。依据 S11、S14。
- **授权。** Android 仅申请联网、用户所选文件或目录的 URI 授权和按需传输通知相关权限。Windows 以普通用户运行。转发默认回环，暴露其他监听地址须显式确认。终端来的剪贴板写入和自动打开链接默认禁用。配置导入使用字段白名单，主机信任、密钥和密码不经会话 JSON 流转。导出显示将包含的主机元数据。诊断默认保存在本机，采集和导出由用户触发。

## 4. 性能预算与实测验收

MB 以 1,000,000 字节计。下表空闲目标用于研发预算；硬上限用于发布验收。会话打开后的负载另测。当前均为目标值。

| 指标 | Windows x64 | Android arm64 | 统一测试条件 |
|---|---:|---:|---|
| 空闲内存 · 研发预算 | ≤100 MB | ≤90 MB | 主页有 100 个会话配置，应用前台稳定，无连接、无队列 |
| 空闲内存 · 发布上限 | ≤150 MB | ≤120 MB | 启动稳定 60 秒后，接下来每 3 秒采连续 10 点；每端独立运行 3 次，报告中位数及最大值，最大值判定 |
| 典型工作负载内存 | ≤220 MB | ≤180 MB | 4 个 SSH 标签、1 个 SFTP 文件页、2 个传输任务；连续采样，记录峰值 |
| 安装包 · 研发预算 | ≤25 MB | ≤30 MB | 每架构完整安装文件，包含随包发布的依赖；符号另存 |
| 安装包 · 发布上限 | ≤50 MB | ≤50 MB | 最终 EXE、签名 APK 各自按文件字节数验收，安装后占用另列 |
| 冷启动 p95 · 首屏可见 | ≤1.2 秒 | ≤1.8 秒 | 应用进程关闭、无自动连接、OS 缓存不清理，每端 30 次；首开和升级后首开另列 |
| 冷启动 p95 · 可操作 | ≤1.8 秒 | ≤2.5 秒 | 首页会话列表可响应输入；独立记录首屏和可操作时间 |
| 交互流畅度 | 滚动帧间隔 p95 ≤25 ms | 滚动帧间隔 p95 ≤25 ms | 60 Hz 参考设备，终端持续输出时滚动 30 秒，测试 3 次并报告慢帧比例 |
| 稳态资源 | 空闲平均 CPU ≤1% 单核 | 前台空闲平均 CPU ≤1% 单核 | 20 次连接、断开和传输循环后记录 15 分钟，复核内存是否持续增长，记录后台进程和唤醒事件 |

| 设计预算分配 | Windows 空闲内存 / 安装包 | Android 空闲内存 / 安装包 |
|---|---:|---:|
| 系统 UI、渲染、平台桥接 | 52 / 6 MB | 48 / 7 MB |
| 共享核心、终端、数据缓存 | 18 / 5 MB | 16 / 7 MB |
| 协议、TLS、网络与安全组件 | 14 / 7 MB | 14 / 10 MB |
| 打包资源与余量 | 16 / 7 MB | 12 / 6 MB |
| 总额 | 100 / 25 MB | 90 / 30 MB |

Windows 采样采用进程树私有工作集，同时报告私有提交与总工作集。Android 采用应用 PID 的 TOTAL PSS，同时记录进程数和 Java/Native 分类。两端指标分别验收。Windows 以 ETW 或配套启动标记计时；Android 用 Macrobenchmark 采 TTID 与可交互标记，使用 Release 或同等优化的测试构建。报告记录硬件、OS、分辨率、构建号、网络条件、工具、原始记录及测试脚本。建议参考设备为 4 核、8 GB、SSD 的 Windows 11 x64 实机和骁龙 695／6 GB 同级 Android arm64 实机。模拟器用于回归及 16 KB 兼容，另安排一台真实 Android 高版本设备完成实机覆盖。依据 S15。

## 5. 测试、交付与发版门槛

| 领域 | v1.0 发布证据 |
|---|---|
| 安装、升级、卸载 | Windows 标准账户安装；Android 真机 APK 安装；两端升级保留会话和队列、卸载过程可验证。记录签名校验及校验值。 |
| 协议互操作 | OpenSSH 的 SSH、SFTP；两种 FTP 服务端实现，例如 vsftpd 与 ProFTPD，覆盖普通 FTP 与显式、隐式 FTPS。检验证书失效、未知 CA、主机名不匹配、SSH 信任变化、私钥口令、跳板与代理。 |
| 终端与命令 | 双端 PTY 尺寸、Vim/tmux、中文/组合字符、IME、软硬键盘、滚动、日志、历史与收藏、路径含引号／空格、多行粘贴、活动标签路由。 |
| 传输与异常 | 大文件和万条目目录、上传／下载、相同文件名、权限拒绝、半途断网、服务器重启、目标修改、应用被杀、恢复校验；对照摘要检查正常与恢复后的文件。模拟 150 ms RTT、1% 丢包及短时断网。 |
| 同步、转发 | 检查单向计划与最终文件集一致；确认冲突、软链接与删除约束；验证三种转发及关闭后端口释放。 |
| 安全与权限 | 使用测试凭据检查数据库、日志、配置导出、诊断和备份；复查 Android Manifest、URI 范围、SSH 算法默认值、FTPS 证书验证和 Windows 安装提权。 |
| 性能与运行时 | 双端 Release 实测内存、包体、启动和稳态资源；提交样件对比、原始记录、环境、脚本和不达标项。 |

最终交付包括完整源码、依赖锁定文件、Windows/Android 构建与打包脚本、双端安装包、测试用例/环境脚本、功能与安全测试报告、内存/包体/启动实测报告和用户文档。用户文档覆盖快速连接、SSH 指纹核对、密钥、终端快捷键、文件同步和恢复。Android 发布 APK 使用独立签名密钥；Windows 安装签名以可用的发布证书为前提，评审时确认签名凭据来源并在交付中记录结果。

## 6. 风险与分期

| 风险 | 设计处理 | 最早验证 |
|---|---|---|
| 加密私钥与 SSH 互操作差异 | 真实 OpenSSH 夹具覆盖三种密钥、加密口令和终端 resize；保留 SSH 适配器替换点 | P0 样件 |
| Android APK 原生库、ABI、16 KB 页 | 固定 NDK，CI 校验每个 ELF 和 APK 对齐，实际启动并握手 | P0 样件 |
| FTPS 服务端证书与数据通道差异 | 逐服务端测试显式／隐式、链不受信、数据通道 TLS、PASV 和代理 | P0 基础，P1 代理 |
| 多语言终端和厂商输入法差异 | 对齐常见全屏程序，建立宽字符／ANSI 输入输出夹具，至少验证两种 Android 输入法 | P0 起 |
| 后台系统回收、SAF 授权失效 | 持久队列和临时件、到期回调、重授权入口；将权限回收纳入测试 | P1 |
| 大目录／弱网挤占 UI 与电量 | 稳定并发、背压、分批列表和脏区域绘制；报告滚动、空闲 CPU 和唤醒 | P0 到发布 |
| 文件状态不一致 | 临时文件、事务、恢复状态验证、覆盖前复查目标；分别测试各协议能力 | P1 |

| 阶段 | 预计 | 结束条件 |
|---|---:|---|
| 评审 | 当前 | 确认矩阵、最低平台版本、参考设备和预算后，进入开发 |
| P0 技术验证 | 1 周 | 交付双端 Release 样件、真实 SSH/FTPS 互操作记录、Qt 对比及依赖锁定决定 |
| P0 核心版本 | 2–3 周 | 双端可安装；快速连接、多标签、终端和各协议基础文件流程通过 |
| P1 功能完善 | 4–5 周 | 完成安全存储、跳板与代理、转发、命令栏、续传队列、同步和恢复的功能验收 |
| P1 发布验证 | 2–3 周 | 双端实机走完验收，提交全套文档、签名状态、安装包和报告 |
| P2 增强 | v1.0 后 | 按矩阵优先级另外排期 |

预计 **9–12 周**，假设两名开发并行、测试资源可用，以及两端真机和发布签名条件可落实。当前需要确认的平台建议是 Windows 11 x64 与 Android 10+ arm64，研发指标与发版上限采用第 4 节数值。

## 参考资料

- S1 · [PuTTY 配置手册](https://the.earth.li/~sgtatham/putty/0.84/htmldoc/Chapter4.html)、[PSFTP 手册](https://the.earth.li/~sgtatham/putty/0.84/htmldoc/Chapter6.html)
- S2 · [MobaXterm 官方功能页](https://mobaxterm.mobatek.net/features.html)
- S3 · [Termius 官方产品与功能页](https://www.termius.com/)
- S4 · [JuiceSSH 历史商店说明存档](https://www.apkmirror.com/apk/sonelli-ltd/juicessh-ssh-client/)
- S5 · [WinSCP 续传](https://winscp.net/eng/docs/resume)、[目录同步](https://winscp.net/eng/docs/task_synchronize_full)
- S6 · [libssh2 官方功能](https://libssh2.org/)
- S7 · [Qt for Android](https://doc.qt.io/qt-6/android.html)、[Qt Android 部署](https://doc.qt.io/qt-6/deployment-android.html)
- S8 · [russh 客户端](https://docs.rs/russh/latest/russh/client/struct.Handle.html)、[流适配](https://docs.rs/russh/latest/russh/client/fn.connect_stream.html)、[russh-sftp 分批目录读取](https://docs.rs/russh-sftp/latest/russh_sftp/client/rawsession/struct.RawSftpSession.html)
- S9 · [curl 协议能力](https://curl.se/docs/features.html)、[证书验证](https://curl.se/docs/sslcerts.html)、[Mozilla CA 包](https://curl.se/docs/caextract.html)、[FTP 续传](https://curl.se/libcurl/c/CURLOPT_RESUME_FROM_LARGE.html)、[FTP 扩展 RFC 3659](https://www.rfc-editor.org/info/rfc3659/)、[FTPS RFC 4217](https://datatracker.ietf.org/doc/html/rfc4217)
- S10 · [libvterm 上游](https://www.leonerd.org.uk/code/libvterm/)
- S11 · [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)、[Inno Setup 免提权安装](https://jrsoftware.org/inno-setup/documentation/topic_setup_privilegesrequired.htm)
- S12 · [Android SAF](https://developer.android.com/guide/topics/providers/document-provider)、[Android 16 KB 页面](https://developer.android.com/guide/practices/page-sizes)
- S13 · [Android 用户发起传输](https://developer.android.com/develop/background-work/background-tasks/uidt)、[前台服务超时](https://developer.android.com/develop/background-work/services/fgs/timeout)
- S14 · [Android Keystore](https://developer.android.com/privacy-and-security/keystore)、[Android 备份排除规则](https://developer.android.com/identity/data/autobackup)
- S15 · [Windows 进程内存计数器](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)、[Android PSS](https://developer.android.com/topic/performance/memory/guide/app-code)、[Android 启动指标](https://developer.android.com/topic/performance/issues/launch-time)

