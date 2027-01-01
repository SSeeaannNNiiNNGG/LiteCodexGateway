# LiteCodexGateway

Windows x64 本地 Codex 网关，使用 Rust 和 Tauri 2 构建。你可以在托盘切换 API 提供商，为每个提供商维护模型列表，并按模型查看用量与估算费用。

**[下载 v2.0.1](https://github.com/SSeeaannNNiiNNGG/LiteCodexGateway/releases/tag/v2.0.1)** · [更新记录](CHANGELOG.md) · [MIT 许可证](LICENSE)

> **AI 编写声明**：本项目的主要代码、界面和文档由 OpenAI Codex（AI）根据项目维护者提出的需求生成并迭代。维护者负责需求和使用反馈。这是独立社区项目，与 OpenAI、LumoSwitch 和各 API 提供商没有官方隶属关系。

## 免责声明与使用边界

本软件按现状提供，不保证无缺陷或持续兼容。v2.0.1 已完成 Windows 发布编译和打包核对，未完成所有账号、上游及登录流程的端到端验证。混合路由仍处于试验阶段。

- **数据和费用**：请求内容、代码和图片可能发送到你选择的上游。开启备用路由或付费回退后，其他提供商也可能收到请求并计费。费用为估算值，以服务商账单为准。请遵守适用的服务条款与数据使用要求。
- **本机访问**：代理监听本机回环地址，普通模型接口不验证本地调用方身份。仅在可信设备上运行，不要将端口暴露到公网。提交 Issue 前，请删除密钥、登录链接、个人路径与敏感日志。
- **配置与重启**：接管前请备份 Codex 配置，重启前保存工作。重启功能可能强制结束桌面端关联进程。作者和贡献者在适用法律允许的范围内不承担因使用软件引起的数据损失、费用或服务中断责任。

MIT 许可适用于项目中可授权的原创部分。第三方依赖、WebView2 组件、商标及源自外部模型目录的模板内容仍受各自权利和许可约束。

## 快速开始

1. 在 Releases 下载 `LiteCodexGateway-Setup.exe`，或完整解压 `LiteCodexGateway-Portable.zip`。安装包未签名，可使用同页 `SHA256SUMS.txt` 核对文件。
2. 添加提供商，填写 API 地址与密钥，获取并启用至少一个文本模型。
3. 点击「接管 Codex」，确认配置后重启桌面客户端。默认地址为 `http://127.0.0.1:15721/v1`。

## 从 1.x 升级与修复旧对话

先从托盘退出 LiteCodexGateway，再覆盖安装，或将绿色版完整解压到新目录后启动。两种版本共享现有数据。首次保存路由或磁贴前将旧版 state.json 备份至 `%LOCALAPPDATA%\LiteCodexGateway\before-2.0.json`。旧用量保留，不根据当前选中的模型重写历史账单。

1. 退出 LumoSwitch，并关闭它的自动接管或开机自启。打开 Lite 的「API 提供商」，核对默认提供商 litecodexgateway 和本机端口（默认 15721）。若显示冲突，点击「接管 Codex」。启动时已经打开的线程可能仍保留旧地址。
2. 新建对话优先使用 Lite。要继续原来的 Lumo 对话，可选「接管旧对话」，确认后仅将 config.toml 内 lumoswitch 的本机 base_url 从 7375 改到 Lite 端口，不编辑历史数据库。保存工作，完全退出并重新打开 ChatGPT。如果原提供商要求额外环境变量或客户端保留旧快照，仍可能需要新建对话。点击「恢复旧地址」可还原 7375。Lumo 再次写配置可能触发冲突提示。
3. 请求日志展示请求模型、实际向上游发送的型号及可取得的回报型号。估价按发送型号计算。用量页显示各模型总 Token、非缓存输入 / 输出 / 缓存读 / 写以及系数后金额。全部包含旧记录、测试及其他来源。常规 API 也可能包括 Codex 自己的后台请求。旧版无来源的记录保留在「旧版 · 未分类」。仅记录经过本程序的流量；其他端口的历史请求不会补记。付费 API 磁贴内的单项和批量测试始终直连该 API。

## 混合路由（Beta）

1. 安装官方 Windows 桌面版，保留至少一张已配置的 API 磁贴。打开「混合路由」，用浏览器登录 ChatGPT Free。独立的官方 Codex App Server 在 `%LOCALAPPDATA%\LiteCodexGateway\OfficialCodex` 中自行维护登录状态；不会导入现有登录文件。退出账号只操作这个独立环境。
2. 打开启用混合路由，选择官方目录列出的 GPT-6 Luna 或 GPT-5.6 Luna，保存路由。模型目录变化时按提示重启。未选择的型号仍按现有 API 磁贴处理。普通额度被明确拒绝时停止尝试，未知状态不代表保证可用。每次请求重新查询，目录可见不能证明模型可用。保留额度机制未单独启用。
3. 付费回退默认关闭。开启后，官方路径在返回内容前失败且当前磁贴启用了完全同名的模型时，可能将上下文发给中转站并计费。官方路线显示为 ChatGPT Free，第三方估算费为零。图片、审核、非 Luna 请求及 API 测试另计。断开账号前请先关闭付费回退。
4. 这是实验性协议适配，不是官方原生跨提供商续聊。每次请求使用独立临时线程，将历史转成文本和最新附件，转交标准函数调用，未支持完整内置工具、所有命名空间、加密推理项及多模态历史。要求支持 isolatedDynamicTools 的 Codex App Server。若无法确认隔离、型号或 Free 权限，将返回错误或按已授权设置回退。并发限制为两次。未登录真实账号验证效果。

## 使用

2.0.1：确认重启前先保存工作并等待任务结束。网关先请求退出并等待最多 5 秒，再进行最多四轮残留进程清理。仅对当前 Windows 会话中的 ChatGPT / Codex 桌面程序及确认属于它的同包相关子进程操作，无法确认父子关系时不按名称强杀独立工具。连续两次确认退出才重新启动一次，否则提示失败。Windows 偶尔会暂时保留已退出程序的托盘图标，鼠标移过一般会刷新。

安装版运行 LiteCodexGateway-Setup.exe，安装到 `%LOCALAPPDATA%\Programs\LiteCodexGateway`。免安装版解压整个 ZIP 后打开 LiteCodexGateway.exe；请保持 WebView2Loader.dll 和 EXE 在同一目录。两版共用当前用户的数据，需 Windows 10/11 x64 和 Edge WebView2 Runtime。安装器使用 Windows 自带的 .NET Framework。发行包未签名。

1. 选择「添加提供商」，填写名称、API 根地址和密钥。示例 `https://api.openai.com/v1` 或 `https://api.anthropic.com/v1`。裸域名自动补 `/v1`，自定义路径请写全前缀，不要包含 `/responses` 等方法名。仅本机允许 HTTP。修改地址后需重新输入密钥。
2. 点「测试连接并获取」请求 `/models`，新发现的 GPT 默认勾选。刷新会保留旧模型和设置；不再使用的模型请手动移除。若上游不提供列表，可在搜索框输入 ID 后点 ＋。单项测试和测试全部会发出真实请求，可能计费。
3. 单击磁贴选择当前 API，拖动排序。模型设置可调整显示名、上下文、提示词和单价。开发者模式下可让不同上游模型映射为相同的 Codex ID。每个磁贴可以指定一个备用，须启用相同的对外 ID。请求发生网络错误、限流、认证错误或服务端故障时按配置重试或转发到指定备用；不按排列顺序轮询。已开始输出后不重放。下一次请求仍先尝试主 API。
4. 点击「接管 Codex」并确认。网关默认只在 `127.0.0.1:15721` 监听，提供 `GET /v1/models` 和 `POST /v1/responses`。上游可选 Responses、Chat Completions、Anthropic Messages。自动模式依据模型名和接口返回选择协议；若服务商对不支持的路径返回非标准错误，请手动选择。转换支持文本、图片输入和标准函数工具，不能等价转换所有厂商专有工具、推理项或服务端会话。图片默认通过原生 Responses 事件返回。
5. 相同目录的 API 切换仅改变路由。模型目录、默认模型或端口发生需要重新加载的变化时，程序询问后才尝试重启 Codex。若 Codex 驻留托盘或无法从开始菜单识别，请手动完全退出后再打开。
6. 关闭窗口后保留托盘和代理。双击托盘打开，右键切换或退出。设置页可以启用登录自启。停止长期使用或卸载前，先「解除接管」，再从托盘退出。安装版通过 Windows 已安装的应用卸载；绿色版可直接移除程序文件。

## 在 Codex 里画图或修改图片

1. 升级时先退出旧版托盘程序。编辑图片 API 磁贴，获取或手动添加 `gpt-image-2.6-sunburst` 等图片模型并勾选。其他命名的图片模型请在「模型设置」勾选「图片生成模型」。仅有图片模型的磁贴可以作为图片来源，不作为聊天模型。单项测试确认后会真实生成一张图片，批量测试跳过图片模型。
2. 编辑当前文本磁贴，选择图片提供商、调用方式和默认图片模型，保存。接管 Codex 后打开新会话。由 1.1 升级时先退出旧托盘程序，用新版再保存一次当前磁贴，以移除网关原先注册的 MCP 项。若提示重新加载，请确认后重启 Codex。
3. 直接输入「帮我画一张横版雪山海报」。编辑时在当前消息附上参考图并描述修改。不要切换到图片模型。若工具列表被禁用或文本模型不支持工具调用，普通对话不保证触发生图。

- **原生 · Responses 图片事件（默认）**：网关向上游文本模型提供内部函数，模型选用时由网关请求选定图片提供商的 Images API，返回 Codex 原生 `image_generation_call`。支持跨磁贴、生成和当前消息内嵌的参考图（最多四张，共约 32 MiB）。图片使用 Codex 的原生存储机制。图片请求单独记账。无 MCP 注册。此模式是网关协议转换，不是上游托管的内置工具。
- **上游原生直连**：同一磁贴需支持 Responses 和指定型号的 `image_generation` 工具。网关把型号写入原生工具并透传结果，不做内部函数转换，不切换到备用。直接使用上游的图片事件，图片费用以其账单为准；单项测试只验证独立 Images API，不能判定直连能力。
- **兼容 · MCP（可选）**：仅显式选择该模式时才注册 litecodex_images。兼容模式和单项测试保存到 `%LOCALAPPDATA%\LiteCodexGateway\Images`。图片服务支持 Base64 或公网 HTTPS IPv4 直链。

## Codex Auto Review

获取模型时首次发现 `codex-auto-review` 会自动勾选；已保存的禁用状态保留。未列出的可手动添加。网关识别大小写及带供应商前缀的型号，并用原始 ID 请求上游。每张磁贴仅启用一个。它保留原模板中的隐藏属性、审核提示和能力字段，不能作为默认对话模型。审核走当前提供商的 `/v1/responses`，不插入图片函数，不跨提供商转发审核内容。单项测试只探测普通 Responses 请求是否可用，不代表 Codex 内置审批会调用它。

网关不会改动 `approvals_reviewer`、权限或审批规则；`review_model` 只用于 `/review`，这里不修改。是否允许自动审批、是否将审核发给自定义提供商，取决于 Codex 客户端、账户及策略。只有实际到达网关的请求会出现在日志和费用里。

## 配置与费用

- 程序仅在接管后更新 `%USERPROFILE%\.codex\config.toml` 中的 `model_provider`、`model_catalog_json`、必要的 `model` 、自己的提供商表及可选的 `[mcp_servers.litecodex_images]` 表。原字段保存到 `litecodexgateway-original.json`，模型目录为 `litecodexgateway-model-catalog.json`。解除接管会恢复原字段。外部更改提供商、目录或地址导致失配时暂停同步。不要让两个工具同时接管。源模板 `templates.json` 内的 `{Model}` 在生成目录时替换，原 LumoSwitch 文件不改动。
- `%LOCALAPPDATA%\LiteCodexGateway` 保存用户设置、DPAPI 加密的密钥、用量与最近 500 条请求元数据。隐私模式停止新记录。导出只含提供商配置，不包含密钥、统计或日志。导入追加磁贴，需补填密钥。更新检查可填自有 HTTPS JSON 地址，字段 `version` 或 `tag_name`，只检查版本，不自动安装；未配置公共更新源。
- 名称或 URL 含 `4router` 时自动匹配，也可手动指定。每个模型按（非缓存输入 × 输入价 + 输出 × 输出价 + 缓存读取 × 读取价 + 缓存创建 × 创建价）÷ 1,000,000，或按成功次数 × 单次价格。每个磁贴先累加再乘系数。当前系数及单价会重算历史数据。动态价格只采用截图可见档，未提供的 codex-auto-review 缓存读取单价按 0 估算。没有用量或价格的项目不能精确计费，以提供商账单为准。自定义单价填 4 个逗号分隔的数字或单个按次价。

## 从源码构建

使用 Windows x64、Rust stable GNU 工具链、MinGW windres 和 PowerShell。源包根目录执行：

```powershell
$env:RUSTFLAGS='-C link-self-contained=yes'
cargo +stable-x86_64-pc-windows-gnu build --release --locked
New-Item -ItemType Directory -Force portable
Copy-Item target/release/LiteCodexGateway.exe portable/
# 从 Cargo 缓存中复制与 Cargo.lock 对应的 x64 WebView2Loader.dll：
Copy-Item "$env:USERPROFILE\.cargo\registry\src\*\webview2-com-sys-0.39.1\x64\WebView2Loader.dll" portable/
Copy-Item README.md portable/
./package.ps1
```

`src/main.rs` 管理桌面与托盘；`settings.rs` 管理 DPAPI 与 TOML；`gateway.rs` 管理路由与用量；`wire.rs` 和 `bridge.rs` 处理协议及流；`ui/` 是内嵌界面，无需 Node 运行时。使用自定义 CARGO_HOME 时请相应调整 DLL 来源。
