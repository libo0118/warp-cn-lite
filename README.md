# warp-cn-lite (Windows 精简中文版)

基于 [Heartcoolman/warp-cn](https://github.com/Heartcoolman/warp-cn)（上游 [warpdotdev/warp](https://github.com/warpdotdev/warp)），参照 [terzigolu/warp-lite](https://github.com/terzigolu/warp-lite) 的隐私与深度精简路线改造的 **Windows 本地优先终端**：

* **完整保留**：简体中文 UI（`warp_i18n`）、自备 API Key 直连大模型（`direct_llm_backend`，支持 OpenAI 兼容 / DeepSeek / Anthropic / Gemini / Ollama 等）、本地 MCP（`~/.warp/.mcp.json`）、外部 CLI Agent 支持，以及 Warp GPU 加速块状终端核心。
* **深度精简（物理删库 + 去遥测 + 免登录）**：
  * **物理删除 12 个外围/云端 crate**：`firebase`、`voice_input`、`warp_tui`、`app-installation-detection`（移除本地端口探测 HTTP 服务）、`integration`、`prevent_sleep`、`preview_proxy`、`computer_use_mcp`、`warp_graphql_schema`（内联至 `crates/graphql`）、`serve-wasm`、`managed_secrets_wasm`、`warp_index_bridge`。
  * **物理删除商业与奖励模块**：删除 `app/src/billing` 与 `app/src/reward_view`，引入 `warp_platform` 编译边界并关闭云端定时 Agent / 升级提示单例。
  * **彻底中和遥测**：中和 `send_telemetry*` 宏及 `TelemetryApi` 的 RudderStack HTTP 上报与磁盘落盘，默认关闭遥测与崩溃上报，Windows `oss` 通道不编入 Sentry。
  * **免登录直进终端**：默认启用 `skip_firebase_anonymous_user` 并在启动与跳过路径加固，永不弹窗要求登录或创建 Firebase 匿名账号。
  * **设置页与 Cargo features 精简**：隐藏 `Account`、`BillingAndUsage`、`Teams`、`WarpDrive`、`Warpify`、`Referrals`、`SharedBlocks`、`CodeIndexing`、`CloudEnvironments`、`WarpCloudAgentAPIKeys`；保留 `Appearance`、`Features`（中文切换）、`Agents`（Direct LLM Base URL + API Keys + 本地 MCP）、`Code`（编辑器与 Review）、`Keybindings`、`Privacy`、`About`；关闭 75 项云端 Oz / 计费 / 共享 / 后台向量索引 / 第三方订阅 feature flags。

## Windows 安装版 & 真绿色便携版（无损升级）

每次构建均同时产出两个版本（含 `.sha256` 校验文件），可前往 [Releases](https://github.com/libo0118/warp-cn-lite/releases) 下载：

1. **安装版（`WarpOssSetup.exe`）**：标准 Windows 安装程序（带右键菜单/PATH 选项）；覆盖安装或卸载重装均**保留用户配置与历史数据**（已移除卸载删除用户数据目录行为）。
2. **真绿色便携版（`WarpOss-x64-portable.zip`）**：
   * 解压后双击 `warp-oss.exe` 即可运行，**零注册表写入、不污染 `%APPDATA%` / `%LOCALAPPDATA%` / `%USERPROFILE%`**。
   * 程序检测到同级存在 `portable` 标记文件（或环境变量 `WARP_PORTABLE_DIR`）时，自动将所有配置、历史数据库、本地加密凭据、日志、主题与 `.mcp.json` 存入同级 `data\` 目录（首次运行自动创建）。
   * **无损升级**：压缩包内不含 `data\` 目录，后期升级只需将新版 ZIP 直接解压覆盖旧目录即可，**绝不覆盖任何个人数据**。
   * 注：Windows 加密凭据使用系统 DPAPI 保护，在本机原 Windows 账号下升级/搬移目录完全保留；若拷贝到另一台电脑，只需重新填入一次 API Key 即可。

也可在 GitHub Actions 中手动触发 `Build Windows App (unsigned)`（`workflow_dispatch`），或推送 `v*` tag 自动构建并同时发布双版本到 Release。

## 自备 API Key（Direct LLM）配置

无需登录 Warp 账号：
1. 打开 **设置 → Agents → Warp Agent（API Keys）**，填写你的 Anthropic / OpenAI 兼容（如 DeepSeek、OpenRouter、本地 Ollama）/ Google Gemini 的 Base URL 与 API Key。
2. 界面语言切换位于 **设置 → 功能 / 通用**。

## 许可证与上游致谢

本仓库继承上游 [warpdotdev/warp](https://github.com/warpdotdev/warp) 协议：客户端主体代码采用 **AGPL-3.0-only**，UI 基础库（`warpui` / `warpui_core`）采用 **MIT**；中文化与 Direct LLM 源自 [Heartcoolman/warp-cn](https://github.com/Heartcoolman/warp-cn)，隐私精简与边界设计参考 [terzigolu/warp-lite](https://github.com/terzigolu/warp-lite)。
