# DEVELOPMENT.md —— 豆包 Agent 监控 开发文档

面向开发者和 AI Agent 的技术文档。用户使用说明见 [README.md](README.md)。
本文件包含：需求规格、数据源调研结论、架构与目录、构建与打包、验收清单与实测结果、实现踩坑、变更记录。

---

## 1. 目标与非目标

**目标**

- 把「PowerShell 采集器 + HTML 看板」重做成单个原生 Windows exe。
- 常驻通知区，右键菜单控制监控启停与退出；关窗不退出。
- 同时采集豆包桌面版与 Doubao CLI 的 Agent 会话，界面可按来源筛选。
- 判定逻辑、字段、status.json 结构沿用旧版，保持外部兼容。

**非目标**

- 不支持 macOS / Linux。
- 不做远程采集、多机汇总、服务端。
- 不写豆包任何数据文件（只读 `.sessions`）。
- 不提供 Agent 粒度的 CPU / 内存归属（客户端无此 API）。
- 不做开机自启（明确禁止）。

---

## 2. 已确认的产品决策

| # | 决策点 | 结论 |
| --- | --- | --- |
| 1 | 平台 | 仅 Windows x64（Win10 / Win11） |
| 2 | 技术栈 | Rust + Tauri 2 + 系统 WebView2 |
| 3 | 数据源范围 | **桌面版 + CLI 双源同时采集** |
| 4 | 来源筛选 | 主界面顶部三枚 pill：全部 / 桌面版 / CLI；默认「全部」，记住上次选择 |
| 5 | 托盘菜单是否含筛选 | **否**，筛选只是视图，不进托盘 |
| 6 | 关闭主窗口 | 隐藏到托盘，进程继续运行 |
| 7 | 左键单击托盘图标 | 打开主界面；右键才弹菜单 |
| 8 | 单实例 | 是，二次启动只聚焦已有窗口 |
| 9 | 开机自启 | **禁止**：不注册 Run 键、不建启动项、不询问 |
| 10 | 首次启动提示 | 提示一次「图标可能被收进 ^ 折叠区，请拖到常驻区」 |
| 11 | status.json | 保留在 %LOCALAPPDATA%，**始终输出全量**并带 source 字段，不受界面筛选影响 |
| 12 | 旧 PowerShell 实现 | 已归档 legacy 目录，加入 .gitignore，永不提交 |
| 13 | 交付物 | 单个便携 exe；安装包与代码签名暂不做 |
| 14 | 界面主题 | 默认**浅色**，右上角可切深色；记住选择，标题栏同步；不跟随系统主题（用户明确要求默认浅色） |
| 15 | 刷新倒计时 | 右上角显示「下次刷新 x.x 秒」，0.1 秒精度，暂停时显示「暂停中」 |
| 16 | 关于面板 | 含版本号、项目地址（可打开）、简介、技术栈、微信赞赏码；赞赏完全自愿，不影响任何功能 |

---

## 3. 依赖与客户端探测

**本工具不依赖安装某个特定客户端，只依赖「数据目录存在且有内容」。**

| 客户端 | 数据根 | 说明 |
| --- | --- | --- |
| 豆包桌面版（工作版） | `%LOCALAPPDATA%\Doubao\User Data\<配置目录>\.doubao\agent_mode\workspace\.sessions` | 配置目录可能是 `Default`、`Profile 1`、`Profile 2`…，**不按目录名过滤**，只要有 `.sessions` 就全部遍历 |
| Doubao CLI | `%LOCALAPPDATA%\doubao_cli\agent_mode\*\workspace\.sessions` | 多个 agent_mode 数字 ID 需全部遍历 |

探测分层，强判据优先：

| 层级 | 判据 | 处理 |
| --- | --- | --- |
| **L0 数据可用** | 目录下存在 `*\agents\*\system\trajectory.jsonl` | 注册为数据源，正常采集 |
| **L1 已装未产生数据** | `Doubao\User Data\*`（任意配置目录）存在；或 `doubao_cli\app\current\doubao.exe` 存在 | 登记为「空源」，提示「请先跑一次 Agent」 |
| **L2 仅安装未启动** | 注册表 HKCU 卸载项 DisplayName≈豆包；开始菜单 豆包.lnk；`HKCU\Software\Classes\doubao` | 引导「请先启动豆包并进入办公模式」 |
| **L3 都没有** | — | 引导页 + 允许手动指定根目录 |

实现约束（来自实测，完整证据见 [docs/data-sources-research.md](docs/data-sources-research.md)）：

- 不能用注册表 `InstallLocation` 定位安装目录——实测为空；只能从 `DisplayIcon` / `UninstallString` 反推。
- 不能硬编码 `C:\Program Files`——实测豆包装在 D: 盘。
- 不能用版本号判兼容——exe 文件版本、注册表版本、npm 包版本三者不同源；只用目录结构判断。
- 进程名不区分大小写，`doubao` 会同时命中两个产品，**统计 CPU 必须按 exe 路径分流**。
- `doubao://` 协议指向独立的 DoubaoLinkRouter.exe，不能当主程序路径用。
- 数据目录内没有客户端标识文件，来源只能靠「枚举到哪条根路径」判定。

**本工具不需要安装「Doubao CLI」本体**：Doubao CLI 只是另一个可能的数据源，没装就不显示它的数据，其余功能不受影响。少装的那一边，界面会在来源行右侧给一个下载按钮（判据与实现见 §6.10）。

---

## 4. 数据源与采集

### 4.1 数据模型

- **Source**：`{ kind: Desktop | Cli, label: "桌面版 · Default" / "桌面版 · Profile 2" 或 "CLI · 8071535342****"（数字 ID 打码）, rootPath }`
- **AgentRecord**：在旧版字段基础上增加 `source`、`sourceKey`
- **主键 = (source, sessionId, agentId)**，不可只用 sessionId（两套客户端各自生成 17 位 id，当前交集为 0，但不保证未来不撞码）

### 4.2 信号

| 信号 | 来源 | 用途 |
| --- | --- | --- |
| 文件体积变化 | 各 Agent 的 `system\trajectory.jsonl` 长度差 | 判断「本轮有写入」 |
| 文件写入时间 | 同上 `LastWriteTime` | 计算空闲秒数 |
| 末条记录 role | 文件尾部 8 KB 内最后一条可解析记录 | `tool` = 等工具返回；`assistant` = 这轮答完 |
| 任务标签 / 角色 | `system\assignment.md` 的 `Role:` 与最后一次「需求」；取不到时退化到 trajectory 首条 user 记录 | 表格任务摘要与角色标签 |
| 进程 CPU | Doubao.exe（桌面）与 doubao.exe（CLI）分别累计 | 整机参考，**不归属单个 Agent，且两产品分列** |

**硬约束：全程只读 `.sessions`，绝不写入、不改名、不移动豆包目录下任何文件。**

### 4.3 采集节奏与性能

- 默认 3 秒一 tick，可配 1–30 秒。
- 首次见到 Agent 时把已有内容作为基线，**不算「刚写入」**，否则启动瞬间全部误判为运行中。
- 文件被截断（长度变小）时重置基线并重算记录数。
- 实测规模 180+ 个 Agent（桌面 163 + CLI 20），其中存在 2 MB 以上大文件；首次全量扫描在**后台线程**完成，首帧先出骨架屏，窗口打开不卡顿。

### 4.4 状态判定

| 状态 | 条件 |
| --- | --- |
| RUNNING 运行中 | 本次采样文件变大 |
| WAITING_TOOL 等工具 | 无新增且末条 role=tool 且空闲 ≤ 20 秒；或末条 role=tool 且空闲 ≤ 5 分钟 |
| THINKING 推理中 | 无新增且空闲 ≤ 3 分钟（末条 role 非 tool） |
| IDLE 空闲 | 空闲 ≤ 15 分钟 |
| DONE 已收工 | 空闲 > 15 分钟 |

阈值（20 秒 / 3 分钟 / 5 分钟 / 15 分钟）应写入 config.json 可改；**界面说明文字必须取配置值**（旧版文案写 15 秒、代码是 20 秒，属既有缺陷，需修掉）。
> 当前实现：阈值仍硬编码在 `monitor.rs` 的 `state` 分支中，抽成 config 是待办项。

---

## 5. 托盘菜单规格

右键托盘图标弹出四项，按当前状态互斥呈现。

| 菜单项 | 行为 | 边界 |
| --- | --- | --- |
| **显示主界面 / 关闭主界面**（同一个按钮，文字随窗口可见状态切换） | 窗口未显示时文字为「显示主界面」：显示 → 取消最小化 → 置前聚焦，并立即拉一次最新快照；窗口已显示时文字为「关闭主界面」：隐藏到托盘（不退出） | 文字必须与实际可见状态一致。所有会改变可见性的入口（本菜单项、左键单击、关闭按钮、单实例二次启动）统一走 `tray::set_main_visible()`，由它负责 show/hide 并同步文字 |
| **开始监控** | 恢复采样，**重建所有文件的 offset 基线** | 不重建基线会把暂停期间的增长误判为「运行中」；运行中时置灰 |
| **暂停监控** | 停 tick、冻结快照，界面出现「已暂停」灰条 | 不清空历史曲线；暂停中时置灰 |
| **关于** | 显示主界面 → emit `about` → 前端打开遮罩面板（版本号取自 `package_info().version`，项目地址一键在浏览器打开） | 只读信息，不改任何状态；不阻塞采集 |
| **退出程序** | 置退出标志 → 停线程 → 最后落盘 → 进程退出 | 禁止用关窗代替；退出后不得残留进程或托盘图标 |

其他托盘行为：

- 左键单击 = 打开主界面（`show_menu_on_left_click(false)`）。
- **暂停状态的可见性三处联动**（`tray::set_paused` 内统一处理，已改 `pub` 供命令层复用）：
  1. 窗口标题 `豆包 Agent 监控` ↔ `豆包 Agent 监控（已暂停）`（`WebviewWindow::set_title`）；
  2. 托盘 tooltip `豆包 Agent 监控` ↔ `豆包 Agent 监控 · 已暂停`；
  3. 界面顶部「监控已暂停，数据停在 HH:MM:SS」横幅（由 `paused` 事件 + `status.paused` 双通道保证不丢）。
  标题栏这一条是为「窗口被其他程序完全挡住、只能看到任务栏」的场景准备的。
- **横幅内嵌「恢复监控」按钮**：暂停横幅右侧带 `.hbtn` 黄色胶囊按钮（`id=btn-resume`），点击走 `#hint` 上的事件委托 → `invoke('set_paused_cmd', { paused: false })` → `tray::set_paused(false)`，与托盘「开始监控」是同一条路径；点击后按钮置 disabled 显示「恢复中…」，失败回退并提示。这样用户不用去翻托盘菜单。
- **关于面板**：`invoke('app_version')` 读版本、`invoke('open_project_url')` → `rundll32.exe url.dll,FileProtocolHandler <PROJECT_URL>` 打开项目页（零新增依赖、不弹控制台）。Esc / 点遮罩 / 点「知道了」均可关闭。
- 关闭窗口 = 立即隐藏到托盘（进程、采集、托盘图标全部保留），**下次从托盘重新打开时**在界面里提示一次「窗口已隐藏到托盘，仍在后台监控」。
  说明：关窗那一瞬间弹出的横幅用户看不到（窗口随后就消失），因此把提示挪到「重新打开」这个用户一定看得见的时机。原生窗口的隐藏/显示不触发 `visibilitychange`，所以由 Rust 侧 `show_main()` 发 `shown` 事件驱动。
- 图标使用多尺寸 .ico（16/20/24/32/48/64/128/256）。
- explorer.exe 重启后图标需自动重注册（`TaskbarCreated`，tray-icon crate 内置）。
- 首次启动提示一次「图标可能被收进 ^ 折叠区」（状态记在 `window.json` 的 `tray_hint_shown`）。
- 托盘菜单**不包含**来源筛选。

---

## 6. 主界面规格

深色看板（卡片 + 表格），在 WebView2 内嵌窗口中呈现，前端为纯静态 HTML/CSS/JS，不引入 Node/Vite。

### 6.1 布局

- 顶部左侧两行：标题（状态点 + 豆包 Agent 监控）、数据源说明、`采集间隔 3s`。右上角两行：主题图标（🌙/☀️）、关于图标（ⓘ）、下次刷新倒计时、更新于时间（第一行），主机名、进程数、每次采样 CPU 增量（第二行）。
- **来源筛选器**：左侧一排 pill，形如 `[ 全部 183 ] [ 桌面版 163 ] [ CLI 20 ]`，括号内为各来源 Agent 数；右侧 `.fbar-right` 只在缺客户端时出现下载按钮（见 §6.10）。
- 6 张统计卡：Total / Running / 等工具 / 推理中 / 空闲 / 已收工，**数字随筛选联动**；列表标题的「活跃 x / y」同样跟随筛选（活跃 = 运行中 + 等工具 + 推理中）。
- 主表：状态胶囊、Agent 名（前置展开箭头 `▸/▾` + `main` 角色标签 + 来源徽章）、任务摘要、记录数、体积、增速（纯文字 `x.x KB/s`，不再带条形图）、最近写入、空闲。**默认只渲染前 10 行**，其余靠底栏按钮追加（见 §6.8）。**点任意一行在其下方展开详情面板**（见 §6.11）。
- 表格底栏（`.table-foot`）：左侧「已显示 x / y 条」，右侧「显示更多记录（再 N 条）」按钮；总量 ≤ 10 或已全部展开时整条或按钮自动消失。
- 底部：判定规则说明 + 已知局限。**界面文案只讲用户看得懂的事**（什么状态代表什么、有什么局限），阈值常量、配置项、实现细节一律不写进前端，写在本文档里。
- 页面最底部：吃豆人横条（`#pac-strip` + canvas，见 §6.9），横向顶到窗口两边、四边无边框、高度只有吃豆人本身那么高。
- **横幅层**：`#hint` 单条横幅，按 `kind` 区分用途（`closing-tray` / `paused` / `resume-err`），互不覆盖；暂停横幅内嵌「恢复监控」按钮。
- **关于遮罩层**：`#about` 对话框，展示版本（取自 `tauri.conf.json`，当前 `v1.0.2`）、项目地址、一句话简介、技术栈、微信赞赏码，以及「在浏览器中打开项目页」「知道了」两个按钮。

### 6.2 筛选行为

- 单选，纯前端过滤，不触发重新采样。
- 筛选状态经 `save_filter` 存入 `window.json`，下次启动保持；默认「全部」。
- status.json 始终全量输出，不随筛选变化。
- **只有一个来源有数据时，筛选器退化**：不给「全部/单源」三枚按钮（只有一个数据源，筛选没有意义），改成一枚虚线静态胶囊 `.fsingle`（`桌面版 163`），并 `title` 说明「只有一个数据源，无需筛选」；`filter` 强制回到 `all`。整排来源行**不再隐藏**，因为右侧还要挂下载入口。
- 暂停状态下筛选仍可用（只是数据不再更新）。

### 6.3 排序与空态

- 排序：状态优先级（RUNNING → WAITING_TOOL → THINKING → IDLE → DONE），同状态按空闲时长升序。
- 筛选结果为空时显示「该来源下暂无 Agent」，而不是空白表格。
- 找不到任何数据源时显示引导页：说明「请先启动豆包桌面版或 Doubao CLI」，并列出已尝试的路径。
- 长时间无写入时保留最后快照并显示采集器心跳时间，避免看起来卡死。

### 6.4 窗口

- 默认 960×820，最小 960×600，记住上次位置与尺寸（`window.json` 的 `geom`）。
  - 960 是**首次启动的默认宽度**，也是允许拖到的**最小宽度**：表格最小宽度 880px，配合 `body` 左右各 24px 内边距刚好不溢出，再窄才出横向滚动条。`persist::restore_geom` 里的 `.max(960)` 与 `tauri.conf.json` 的 `minWidth` 必须同步改，否则老配置存过更小的尺寸时会被恢复成低于最小宽度。
  - 老用户升级后仍按上次记住的尺寸打开（想回到 960 就手动拖一次，下次即记住）。
- 启动时窗口**先隐藏创建**（`visible: false`），恢复几何后再 `show()`，避免「先按默认尺寸显示再跳一下」以及 WebView 滚动锚定把内容顶到页面底部。
- **关窗与最小化都不退出，行为一致**：`on_window_event` 里 `CloseRequested` 走 `prevent_close()` + 存几何 + `tray::set_main_visible(false)`；`Resized` 事件里用 `is_minimized()` 判断最小化，命中就**先 `unminimize()` 再 `set_main_visible(false)`**——顺序不能反：`unminimize()` 底层是 `ShowWindow(SW_RESTORE)`，对已隐藏的窗口会把窗口重新显示出来；反过来先还原再隐藏，窗口只是短暂经过还原态，下一帧就被隐藏，任务栏也不会留条目。若只 hide 不 unminimize，之后从托盘 `show()` 出来仍是「最小化」状态，只剩任务栏一个空壳。
- 最小化隐藏**不写 `window.json`**（避免把最小化后的异常尺寸存成几何），也不重复弹「已缩到托盘」的首启提示，那个提示只挂在关闭路径上。
- 数据刷新为事件驱动推送 + 1.5 秒轮询兜底；status.js 已彻底废弃。
- 首次扫描期间显示骨架屏，不阻塞窗口显示。
- **横幅出现/消失时的滚动保护**：插入或移除 `#hint` 会改变上方内容高度，Chromium 的滚动锚定会把整页顶走（表现为横幅被滚到视口上方、表格中段变首屏）。`showHint`/`hideHint` 在改动 DOM 前后记录并还原 `window.scrollY`。

### 6.5 版本与关于

- 版本号唯一事实来源：`src-tauri/Cargo.toml` 的 `[package] version` 与 `src-tauri/tauri.conf.json` 的 `version`，两处必须一致；前端通过 `package_info()` 读取，不硬编码。
- 项目地址常量：`main.rs` 的 `PROJECT_URL`（`https://github.com/markgzhou/Doubao-Agent-Monitor`），改地址只改这一处。
- 关于面板底部有微信赞赏码（`src/assets/wechat_support.jpg`，构建时打进 exe；改图后必须同步到 `src/assets/` 再重新编译，否则 exe 里还是旧图）；**不得**放任何付费/解锁类入口，工具全功能免费。
- 两个入口同一个面板：托盘右键「关于」、界面右上角 ⓘ 图标（`#about-btn` → `openAbout()`）；都属于只读展示，不改变监控状态。

### 6.6 主题（浅色 / 深色）

- 默认 **light**，用户点右上角的**图标按钮**切换（不是两个文字按钮）：浅色下显示月亮（点一下变深色），深色下显示太阳（点一下变浅色）——图标表示「点完会变成什么」，`title` 同步为「切换到深色 / 切换到浅色」。两个 SVG 同时存在，用 `html.dark .i-moon{display:none}` / `html:not(.dark) .i-sun{display:none}` 切换，避免 JS 拼 SVG。
- 图标按钮与「关于」按钮同属右上角一排（`h-7 w-7`、1px 描边、hover 变底色），都可 Tab 聚焦 + 空格触发。
- 配色走 Tailwind 调色板 + `dark:` 变体：浅色一套工具类、`dark:` 一套，两者写在同一处（见 §6.13）。新增颜色优先用调色板里已有的档位（`emerald/amber/blue/sky/slate`），需要新色相时在 `tools/tailwind/input.css` 的 `@theme` 里加 token，禁止在 HTML/JS 里写裸色值。
- 深色判定统一挂 `<html class="dark">`（`@custom-variant dark (&:where(.dark, .dark *))`），与 `color-scheme: light|dark` 一起切换，滚动条与表单控件才会跟着变。
- 原生标题栏配色：`WebviewWindow::set_theme(Some(Theme::Light|Dark))`（DWM 深色标题栏），三处调用——启动前（`setup()` 里 `show()` 之前，避免白闪）、切换时（`save_theme`）、页面加载后校准（`sync_theme`，只改标题栏不落盘）。
- 持久化：`window.json` 的 `theme` 字段（`light` / `dark`，缺省 light）。`localStorage['dam.theme']` 只是首屏防闪副本，`window.json` 为准——启动时用 `load_theme()` 覆盖一次。
- 采集线程、托盘、状态栏与主题无关，不参与重绘。

### 6.7 下次刷新倒计时

- 位置：右上角第一行左侧，形如 `下次刷新2.7秒`（**标签与数字之间不留空格**，数字与「秒」之间也不留）；右侧紧跟 `更新于 19:07:14`（该行 `#ts`，取 `status.ts`，即本机最近一次成功采样的时间）。
- 精度 0.1 秒，`setInterval(tickCountdown, 100)`；数字用 `min-width` + 右对齐，避免每 0.1 秒宽度跳动。
- 基准是**收到数据的本地时刻**（`markNextRefresh(interval)` = `Date.now() + interval * 1000`），不是采样线程的服务器时间，避免时钟漂移导致长期偏差；只在真正拿到新快照时重置（`pull()` 有新数据 / `status` 事件），改筛选不重置。
- 归零后钳在 `0.0`，等下一拍自然刷新；暂停时显示「暂停中」并清空 `#cd-unit`（秒字）。

### 6.8 列表分页（默认 10 条）

- 常量：`PAGE_FIRST = 10`、`PAGE_STEP = 30`，`limit` 只在前端内存里，不落盘。
- 排序在 `visibleAgents()` 里已定（未收工的在前、已收工的靠后），`render()` 只做 `list.slice(0, limit)`，不改变排序语义。
- 底栏文案：「已显示 10 / 183 条（未收工的排在前面）」；按钮文案带剩余量：「显示更多记录（再 30 条）」，剩不足 30 条时显示实际条数。
- 到底时按钮隐藏、文案变成「已显示全部 N 条」；列表总量 ≤ 10 时整条底栏不出现。
- **定时刷新不清空分页**：`limit` 不在 `render()` 里重置，否则每 3 秒采集一次就会把用户展开的列表收回去；只有**切换来源筛选**时回到 10（`filterbar` 的点击处理里 `limit = PAGE_FIRST`）。
- 分页只影响渲染，不影响统计卡与 status.json：卡片永远按完整筛选结果计数。

### 6.9 底部吃豆人（装饰）

- 位置：页面最底部 `.pac-strip`（高 **20px**），内嵌 `<canvas id="pac">`。**横向铺满**：`margin: auto -26px -40px` 抵掉 `body` 的左右各 26px 与底部 40px 内边距，左右直接顶到窗口边缘；**四边无边框、无背景、无圆角**，`pointer-events: none` 保证它挡不住任何点击。高度等于吃豆人自身直径 + 2px，没有上下留白。
- **不悬浮**：早先试过 `position: sticky; bottom: -1px` 让它挂在视口底边，但会盖住表格最后一行——现在它老老实实在文档流里吸底，内容超一屏时要滚到底才看得见，不遮任何东西。
- **像素风画法**：整只吃豆人按 9×9 网格拼，每格 `CELL = 2px`（直径 18px），用 `fillRect` 逐格填充（`imageSmoothingEnabled = false` + CSS `image-rendering: pixelated`）。身体判据是「格心到圆心距离 ≤ √20.25」，轮廓是圆角锯齿而不是光滑圆弧；嘴是朝右的像素扇形缺口（`|dy| ≤ dx·tan(a) + 0.35` 的格子被挖掉）；眼睛是右上方一颗 2×2 像素块。
- 为什么是 9×9 而不是把 13×13 缩放一半：13 格配 1.5px 的格子会落在半像素上，`pixelated` 下会出现粗细不均的锯齿；换 9 格 × 2px 才能在 20px 里保持每个像素块一样大。
- **只有豆子靠近才张嘴**：`mouthHalf()` 先算最近一颗还没被吃掉的豆子离吃豆人的水平距离——`> OPEN_FAR(39px)` 闭嘴（半角 0），`OPEN_NEAR(14px) ~ OPEN_FAR` 之间按 `CHOMP = 0.34s` 余弦「嚼」几下（0.30~1.0 倍开度），`< OPEN_NEAR` 一直张到最大（`MOUTH_MAX = 0.55` rad ≈ 32°）等豆子进嘴。**不再无条件一直张嘴。**
- 嘴别张太大：像素格上，半角到 46° 时 `|dy| ≤ dx·tan(a)` 会把右侧整列都吃掉，剩下的只是一道**竖着的黄月牙**，完全不像吃豆人。实测 0.45~0.55 rad 才既看得出楔形嘴、又保住右上/右下两片「嘴唇」，所以定 0.55。
- 豆子：像素方块，小豆 `5px`、大豆 `8px`，约 32% 概率出大的；以 `SPEED = 70 px/s` 从右往左走，越过 `EAT_X = PAC_X + 6` 就删除，随后在右边界外按 **55~150px** 随机间距补新的（同屏十来颗，密度够满但不至于糊成一条）。豆子颜色是暖琥珀色（`--pellet`），不用灰蓝——灰蓝方块在浅色底上像界面里的占位骨架，和黄色吃豆人对不上眼。
- 吸底：`body` 改为 `display: flex; flex-direction: column; min-height: 100vh`，条上 `margin-top: auto`——内容不满一屏时它贴在窗口底边，内容超一屏时跟在 footer 之后。
- 首屏滚动：数据填充 + 吸底会让 Chromium 的滚动锚定把页面顶到最底部（实测 `scrollY = docH - ih`），所以 boot 里 `window.scrollTo(0,0)` 之后再 `requestAnimationFrame` 归一次位。
- 颜色不写死：`--pac`（吃豆人）、`--pellet`（豆子）、`--pac-eye`（眼睛），两个主题各定义一次；canvas 不认 CSS 变量，靠 `MutationObserver` 监听 `<html class>` 变化后重取。
- 省电约定：`prefers-reduced-motion: reduce` 时不跑 rAF，只画一帧静态画面（3 颗豆子 + 闭嘴）；`visibilitychange` 隐藏时停、显示时续；`dt` 上限 50ms。
- 纯装饰：不参与任何监控逻辑，不出现在 status.json，不占交互。
- 视觉自检手段：`getImageData` 数吃豆人包围盒内的非透明像素（闭嘴 ~1080、张嘴 ~830，本机实测 828 vs 1080），差值非零才说明「靠近张嘴」真的在跑；比肉眼看截图可靠。

### 6.10 来源行的「还没装」下载入口

- 目的：用户机器上只装了一半时，直接在本程序里给出口子，不用自己去找下载页。
- 探测（Rust `sources::detect_installed()`，纯文件系统，不 spawn 进程、不读注册表）：
  - 桌面版：`%LOCALAPPDATA%\Doubao\User Data` 或 `%LOCALAPPDATA%\Doubao\Application` 或 `%LOCALAPPDATA%\Programs\Doubao` 存在；
  - CLI：`%LOCALAPPDATA%\doubao_cli\app\current\doubao.exe` 存在或 `%LOCALAPPDATA%\doubao_cli` 目录存在，或 PATH 上能扫到 `doubao.{exe,cmd,bat,ps1}`（npm 全局安装的 `doubao.cmd` 就落在这条路上）。
- 前端：启动时与每 20 秒调一次 `clients_installed`（`refreshInstalled()`），**只渲染缺的那一个**：`下载豆包桌面版` / `下载 Doubao CLI`；两个都装了右侧 `display: none`，不占位。
- 跳转：`open_client_download(which)`，`which` 只认 `desktop` / `cli`，映射到 `main.rs` 的 `DOWNLOAD_DESKTOP_URL` / `DOWNLOAD_CLI_URL` 常量后走 `open_url()`（`rundll32.exe url.dll,FileProtocolHandler`，与「在浏览器中打开项目页」同一套），**不接受任意 URL**，避免变成跳板。
- 按钮点击后临时 `disabled` 1.2 秒防连点；探测失败（invoke 报错）时按「都装了」处理，宁可不显示也不误报。

### 6.11 行展开详情（点一行看更多）

- 触发：点表格任意数据行（`tr.row`，整行 `cursor: pointer`），在该行下方插入一行 `tr.detail-row`（`colspan=9`）；再点该行或面板右下「折叠」收起。Agent 名前有 `▸/▾` 箭头指示状态。
- **展开状态跨刷新保持**：`expanded: Set<key>`，`key = 来源|会话|Agent`；`render()` 只在 `expanded.has(key)` 时渲染详情行，3 秒一次的采集重绘不会把它收回去。切来源筛选/翻页不主动清空（key 不同自然不显示）。
- 面板内容：任务**全文**、来源（含 profile 标签）、状态、Agent ID、会话 ID、角色（`agentRole`，缺失时退回末条 `role`）、创建时间、最近写入、空闲时长、记录数、体积、增速。
- **任务全文是点开才读的**：`get_status` 里每行只带 56 字摘要（`assignment_info` 里 `truncate_chars(..., 56)`），否则 186 条任务 × 每 3 秒写一次的 `status.json` 会白白膨胀到几百 KB。展开某行时，`render()` 对 `expanded` 里的行调 `loadFullTask(a)` → 新命令 `task_full(sourceLabel, session, agent)`：按 `sourceLabel` 在 `sources::discover()` 里找到对应根目录，拼 `<root>/<session>/agents/<agent>/system/assignment.md` 取「最后一次需求」后的正文（`sessions::assignment_task_text`，上限 6000 字），为空再退回 trajectory 首条 user 记录。`session`/`agent` 只接受单层普通名字（`safe_component` 挡 `..`、斜杠、盘符），不接受任意路径。
- 取回的结果按 `来源|会话|Agent` 存在 `fullTasks: Map`，`fullPending: Set` 防重复请求；到达后如果这行还展开着就 `render()` 一次把摘要换成全文。「复制任务」「复制全部信息」用 `taskOf(a)`，即全文优先、摘要兜底。
- 复制：`navigator.clipboard.writeText` 优先，失败时退回隐藏 `textarea` + `execCommand('copy')`（WebView2 里偶尔拿不到剪贴板权限）。四个按钮——复制任务 / 复制 Agent ID / 复制全部信息（按 `字段: 值` 逐行拼，便于贴到 issue）/ 折叠；点完 1.1 秒内显示「已复制」，失败显示「复制失败」。
- 事件全部走 `#rows` 上的一个委托：先判 `[data-copy]`，再判 `[data-collapse]`，最后才当行点击处理，避免点复制按钮顺带折叠。
- 样式：`.detail` 用面板浅底色（`bg-slate-50/80` / 深色 `#0d131c`）打底 + 左侧 3px 竖线，`dk/dv` 两行式字段网格（`auto-fill minmax(210px,1fr)`），窄窗口自动堆叠；展开行 `tr.row.open` 与 `tr.row.dim` 的透明度规则要分清（已收工整行 0.6，展开时行底色高亮）。

---

### 6.13 样式实现（Tailwind v4 编译产物）

- **运行时仍然不依赖 Node**：`src/style.css` 是 `tools/tailwind/input.css` 的**编译产物**，和别的静态资源一样在 `cargo build` 时内嵌进 exe；仓库里同时提交源文件与产物。
- 改样式的流程：改 `tools/tailwind/input.css` 或 `src/index.html` → 跑 `tools\build-css.cmd`（首次会自动 `npm install` 到 `tools/node_modules`，已 gitignore）→ `cargo build` 重新内嵌。**不要手改 `src/style.css`**，下次编译会被覆盖。
- 分层约定：
  - `src/index.html` 用**工具类**（`flex/gap-2.5/rounded-xl/dark:bg-[#101722]` 等）描述静态结构，没有语义组件类，改版式直接改这里。
  - `src/app.js` 是命令式 `innerHTML` 渲染，它拼出来的类名（`.pill .s-RUNNING`、`.badge.desktop`、`.caret`、`.num-col`、`.detail/.dk/.dv`、`.hint`、`.opt/.sw`、`.modal.show` 等）必须在 `input.css` 的 `@layer components` 里定义——**改这些类名要同时改 app.js**，否则表格掉样式。
  - 少数规则故意用原生 CSS 而不是 `@apply`：`.modal{display:none}/.modal.show{display:flex}`（`.hidden` 在 utilities 层会赢过 components 层）、`.opt .sw` 的 `:checked +` 滑轨、`.caret` 三角形的 border 拼法。
- 排版基准：间距 4px 刻度（`gap-2.5 / px-3 / py-2.5`），字号四档——表头 11、正文 12.5、数字 13、统计卡 26；数字列一律 `tabular-nums`，避免 3 秒一刷新时列宽跳动。
- 表格：外层 `max-h-[58vh] overflow-auto` + `thead th` sticky（sticky 放在 `base` 层，`th` 自身再带 `bg-*/95 + backdrop-blur`），窗口宽度不足时内部横向滚动而不是把列切掉；`tbody td:has(> .task){max-width:0}` 把任务列压住，长任务只截断不撑宽表格。
- 增量提示：`.rate`（增速有读数时的绿色）、`.muted`（无读数时的灰横杠）由 app.js 拼在单元格上。

---

### 6.12 防止计算机进入休眠 / 睡眠（运行期开关）

- 位置：来源筛选行下面一行的「电源」条（`#optbar`），一枚胶囊开关 `防止计算机进入休眠/睡眠`（`label.opt` + 隐藏的原生 `input[type=checkbox]#keep-awake` + `.sw` 滑轨）；开启时胶囊转绿，右侧注释文字变为「已开启 · 退出程序后自动恢复系统原设置」。
- **实现方式是运行期申明，不是改配置**：`src-tauri/src/power.rs` 里一条常驻线程调用 `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)`，取消时同线程调 `SetThreadExecutionState(ES_CONTINUOUS)` 撤销。因为 `ES_CONTINUOUS` 的状态是**按线程**记的、且随调用线程结束而失效，所以：正常退出、崩溃、任务管理器强杀，都不会留下「永不休眠」；也完全不碰注册表 / 电源计划 / `powercfg`，用户机器上没有任何需要还原的配置。
- 线程模型：`spawn_worker()` 在 `setup` 里启动一次，`KEEP_AWAKE: AtomicBool` 是唯一状态；开关变化通过 `mpsc` 的 `Sender` 叫醒工作线程（`recv_timeout(60s)` 只是兜底重查），避免轮询空转 CPU。
- 只阻止**系统睡眠**，不申请 `ES_DISPLAY_REQUIRED`：屏幕该熄灭还是熄灭，比「强制亮屏」打扰小，也不影响用户「锁屏后息屏」的习惯。
- 命令：`keep_awake_state() -> bool`（页面加载时同步真实状态，重载不错位）、`keep_awake_set(on: bool) -> bool`（返回设置后的实际状态）；前端失败时回滚勾选并弹提示横幅。
- **不落盘**：刻意不写进 `window.json`——需求就是「只在软件开着的时候有效」，每次启动都从关闭状态开始。
- 退出兜底：`RunEvent::ExitRequested` 里调 `power::release()`（先放下开关让工作线程撤销申明），进程结束时系统也会清掉残留。
- 自检方式：管理员命令提示符 `powercfg /requests`，勾选时本程序出现在 `SYSTEM:` 下，退出后消失。

---

## 7. 文件与路径

| 用途 | 位置 |
| --- | --- |
| 程序 | 单个 `DoubaoAgentMonitor.exe`，用户自选位置（含 U 盘） |
| 对外快照 | `%LOCALAPPDATA%\DoubaoAgentMonitor\status.json`（临时文件 + rename 原子写） |
| 配置 | `%LOCALAPPDATA%\DoubaoAgentMonitor\config.json`（阈值、采样间隔、手动指定的数据源） |
| 界面状态 | `%LOCALAPPDATA%\DoubaoAgentMonitor\window.json`（窗口尺寸/位置、当前筛选、界面主题、托盘提示是否已展示） |
| 日志 | `%LOCALAPPDATA%\DoubaoAgentMonitor\logs\app.log`，5 MB 滚动，保留 3 份 |

**不得**向 exe 所在目录写任何运行时文件（exe 可能位于 Program Files 或无写权限目录）。

status.json 字段与旧版兼容：`ts / tsFull / root / tick / interval / machine{host,procs,cpuTotal,cpuDelta} / summary{total,running,waiting_tool,thinking,idle,done} / history[{t,running,total}] / agents[{session,agent,created,bytes,records,rateKBps,role,agentRole,idleSec,lastWrite,task,state}]`。

新增字段：`sources[{kind,label,rootPath,agents}]`、每个 agent 的 `source`；暂停时 `paused: true`；`machine` 内 CPU 拆为 `cpuDesktop` / `cpuCli`（`cpuTotal` 保留为两者之和以兼容）。

---

## 8. 非功能需求与已知限制

- **启动**：双击到窗口可见 ≤ 1.5 秒（骨架屏可先出，数据随后填充）。
- **资源**：常驻内存 < 150 MB；空闲 CPU < 1%。
- **权限**：普通用户，不触发 UAC。
- **网络**：不发起任何外部请求。
- **稳定**：采样线程异常不得拖垮进程；崩溃重启不残留互斥量/托盘图标；窗口隐藏时不丢数据。
- **可观测**：日志记录启动、探测到的数据源列表、暂停/恢复、退出、异常。

已知限制（界面需明示）：

- 批量写盘：Agent 等长命令时文件完全静止，看起来像空闲，需叠加末条 role 与 CPU 判断。
- 进程与 Agent 非一一对应：一个进程服务多个会话，CPU 只能作整机参考。
- 托盘图标首次可能被 ^ 折叠，程序无法自行固定。
- 双源合计 180+ 个 Agent 时，首次扫描有数百毫秒开销。

---

## 9. 目录结构与仓库约定

```
DoubaoAgentMonitor\
├─ src\                          # 前端（纯静态，运行时无 Node/Vite）
│  ├─ index.html                 # 结构用 Tailwind 工具类
│  ├─ app.js                     # 事件监听 + 轮询兜底 + 渲染 + 主题/倒计时
│  ├─ style.css                  # 编译产物（tools/tailwind/input.css 生成，勿手改）
│  └─ assets\
│     └─ wechat_support.jpg      # 关于面板里的赞赏码（构建时打进 exe）
├─ src-tauri\
│  ├─ Cargo.toml / Cargo.lock
│  ├─ tauri.conf.json
│  ├─ build.rs
│  ├─ capabilities\default.json   # WebView 权限清单（事件监听等）
│  ├─ icons\icon.ico(+png)
│  └─ src\
│     ├─ main.rs                  # 装配：单实例 → 托盘 → 窗口 → 采样线程
│     ├─ app_state.rs             # 暂停开关、配置、历史环形缓冲
│     ├─ sources.rs               # 数据源探测与枚举（桌面 / CLI）
│     ├─ sessions.rs              # 尾读 role、分块计数、assignment 解析
│     ├─ monitor.rs               # 采样主循环 + 状态机
│     ├─ tray.rs                  # 菜单构建、事件、互斥 enable/disable
│     ├─ persist.rs               # status.json 原子写、config/window、几何记忆
│     ├─ power.rs                 # 「防止休眠」运行期申明（SetThreadExecutionState，不落盘）
│     └─ sysinfo_probe.rs         # 双产品 CPU 分流统计
├─ tools\                         # 开发期脚本（不参与打包）
│  ├─ build-css.cmd               # 生成 src/style.css（Tailwind CLI，需 Node）
│  ├─ package.json                # 仅声明 Tailwind devDependency
│  ├─ tailwind\input.css          # 样式源文件（@theme + @layer components）
│  ├─ make-icon.ps1               # 生成多尺寸 ico
│  ├─ capture-window.ps1          # 截本程序窗口，做界面自检
│  ├─ click-window.ps1            # 按窗口内坐标点击（回归用）
│  ├─ close-window.ps1            # 发 WM_CLOSE，等同点关闭按钮
│  ├─ win-probe.ps1               # 窗口可见性 / 单实例 / 进程存活检查
│  ├─ tray-probe.ps1              # 确认托盘图标已注册并截图菜单
│  └─ tray-click.ps1              # 真实点击托盘菜单某一项（回归用）
├─ dist\                          # 便携 exe 输出目录（.gitignore）
├─ docs\
│  ├─ data-sources-research.md    # 双客户端调研证据
│  ├─ screenshot.png              # README 主图（主界面）
│  ├─ screenshot-bottom.png       # README 副图（页面底部吃豆人条）
│  └─ wechat_support.jpg          # 赞赏码原图（同图也打进 exe）
├─ legacy\                        # 旧 PowerShell 实现（.gitignore）
├─ .gitignore
├─ README.md                      # 用户文档
└─ DEVELOPMENT.md                 # 本文件
```

`.gitignore` 至少包含：`legacy/`、`src-tauri/target/`、`dist/`、`tmp/`、`node_modules/`、`*.pdb`、`*.tmp`、`status.json`、`status.js`、`.DS_Store`、`Thumbs.db`。

### 迁移与清理状态

- 已归档到 legacy 目录：`collector.ps1`、`启动监控.cmd`、`停止监控.cmd`、`stop.ps1`、`Agent监控.lnk`、`dashboard.html`、`status.json`、`status.js`。
- 新前端从 `legacy/dashboard.html` 取样式与表格结构重写到 `src/`；数据层由 JSONP 改为 Tauri 事件。
- 新实现必须修掉旧版三处缺陷：
  1. 停止采集依赖命令行字符串匹配 `*AgentMonitor*`，目录改名即失效 → 改为单实例插件 + 进程内退出标志；
  2. 界面说明 15 秒、代码 20 秒不一致 → 统一取配置值；
  3. 任务标签只靠中文「需求」定位 `assignment.md` → 改为多关键字（需求 / Requirement / Task）+ 退化到 trajectory 首条 user 记录。

---

## 10. 构建与打包

- 构建（实际采用，已实测）：在 `src-tauri\` 下执行 `cargo build --release`，**不需要安装 tauri-cli**。
  原因：`tauri.conf.json` 使用静态 `frontendDist: "../src"`，前端文件在编译期由 `generate_context!` 直接嵌入二进制。
- 产物：`src-tauri\target\release\doubao-agent-monitor.exe`，便携单文件，**6.62 MB**（6937088 字节，含赞赏码图片；目标 ≤ 10 MB，达标）。
- 打包后复制到 `dist\DoubaoAgentMonitor.exe`（`dist/` 在 .gitignore，不进 git）。
- 体积优化：`lto = true`、`opt-level = "s"`、`strip = true`、`codegen-units = 1`（release 首编约 4 分钟，增量约 1 分钟）。
- 工具链要求：Rust（x86_64-pc-windows-msvc）+ MSVC Build Tools + Windows SDK；WebView2 Runtime 由系统提供。
- **只改前端（`src\*.html/js/css`）时的正确做法**：`cargo clean -p doubao-agent-monitor` 后再 `cargo build --release`。
  只 touch 文件 mtime 不够——本仓库实测出现过「源码已改、exe 里仍是旧前端」的陈旧嵌入（踩坑 #21）。
- 集成后自检：`dist\DoubaoAgentMonitor.exe` 与 `target\release\doubao-agent-monitor.exe` 用 `Get-FileHash` 比对应一致；
  界面文案要按截图或 DevTools 确认，不要假定「重新编译过就一定生效」。
- 安装包与代码签名暂不做；未签名 exe 首次运行出现 SmartScreen 提示属预期。
- **不提供开机自启**：不写 Run 键、不放启动文件夹、不加计划任务。

---

## 11. 验收清单与实测结果

「实测」列为 2026-12-20 在机器（Windows 11 + 桌面版豆包 2.41.12 + Doubao CLI 2.41.1，183 个 Agent）的实际结果，测试脚本见 `tools\`。

| # | 前置 | 操作 | 预期 | 实测 |
| --- | --- | --- | --- | --- |
| 1 | 桌面版有活跃 Agent | 双击 exe | 窗口出现、数据填充、托盘图标出现 | ✅ 通过 |
| 2 | 双源都在跑 | 看表格与来源徽章 | 两源同时出现，来源正确 | ✅ 桌面版 163 + CLI 20 |
| 3 | 同上 | 看筛选器 | 三枚 pill 计数与实际一致 | ✅ 全部 183 / 桌面版 163 / CLI 20 |
| 4 | 同上 | 点「CLI」 | 只剩 CLI 行，卡片同步 | ✅ 卡片与「活跃 x / y」同步变化 |
| 5 | 同上 | 关闭再打开主界面 | 仍停留在「CLI」 | ✅ `window.json` 记 `filter=cli`，重启后仍为 CLI |
| 6 | 只装了桌面版（无 CLI 数据） | 打开主界面 | 不给筛选按钮，左侧显示一枚静态「桌面版 N」胶囊（`.fsingle`），右侧下载入口照常工作 | ⚠️ 未实测（本机两源都有数据；逻辑已用 DOM 桩验证 `hasFpill=false`） |
| 7 | — | 右键托盘图标 | 第一项随窗口状态显示「显示主界面」/「关闭主界面」；暂停可用、开始置灰 | ✅ 截图确认（可见时=关闭主界面，隐藏时=显示主界面） |
| 8 | — | 点「暂停监控」 | 数据静止、出现「已暂停」、两项互换 | ✅ `paused=true`、横幅出现、菜单互换置灰 |
| 9 | 暂停一段时间 | 点「开始监控」 | 恢复后无虚假 RUNNING | ✅ tick 继续、CPU 基线重建（3.4s 而非累积值） |
| 10 | 窗口可见 | 点关闭按钮 | 窗口消失、进程与图标仍在 | ✅ 隐藏后 visible=false、进程存活；提示改为「下次打开时」 |
| 11 | 窗口已隐藏 | 左键单击图标 | 窗口显示并聚焦、数据最新 | ✅ 并弹出托盘说明横幅，菜单第一项变回「关闭主界面」 |
| 11b | 窗口可见 | 菜单「关闭主界面」 | 窗口隐藏、进程与图标仍在、菜单第一项变「显示主界面」 | ✅ 隐藏后 visible=false，再次点同一项可重新打开 |
| 12 | 运行中 | 再双击 exe | 不产生第二个进程 | ✅ 进程数恒为 1，窗口被唤起 |
| 13 | 运行中 | 菜单「退出程序」 | 进程与图标消失 | ✅ 进程退出、托盘窗口消失 |
| 14 | 无任何客户端数据 | 双击 exe | 引导页与已尝试路径，不白屏 | ⚠️ 未实测（本机两源都有数据） |
| 15 | 双产品同时在跑 | 看 CPU 指标 | 两产品分别统计 | ✅ 桌面版 11445s / CLI 1067s，未混算 |
| 16 | 180+ 个 Agent | 首次打开 | 不卡顿，骨架屏先出 | ✅ 180+ 行滚动流畅 |
| 17 | 任意时刻 | 查 Run 键 / 启动文件夹 | 无任何自启项 | ✅ HKCU/HKLM Run 与启动文件夹均无本程序 |
| 18 | 手动重启 explorer.exe | 观察托盘 | 图标自动重新出现 | ⚠️ 未实测（tray-icon 已内置 TaskbarCreated 重注册） |
| 19 | — | 右键托盘图标 | 菜单五项：显示/关闭主界面、开始监控、暂停监控、分隔线、关于、退出程序 | ✅ 截图确认（`menu-about.png`） |
| 20 | — | 点「关于」 | 窗口显示并弹出关于面板，版本显示 v1.0.0、地址与按钮排版正常 | ✅ 截图确认（`dam-about.png`） |
| 21 | 关于面板打开 | 点「在浏览器中打开项目页」 | 系统默认浏览器打开 GitHub 项目页 | ⚠️ 未点击实测（避免在用户机器上强制弹浏览器；实现为 `rundll32 url.dll,FileProtocolHandler`） |
| 22 | 暂停中 | 点暂停横幅里的「恢复监控」 | `paused` 转 false、横幅消失、标题去除「（已暂停）」、采集继续 | ✅ `paused=false`，采集次数 3→5 继续增长，标题恢复「豆包 Agent 监控」 |
| 23 | 首次启动（无 `theme` 字段） | 打开主界面 | 默认浅色，右上角「浅色」高亮，标题栏也是浅色 | ✅ 截图确认（`dam-light.png`），标题栏白底 |
| 24 | 浅色下点「深色」/键盘切回「浅色」 | 观察界面与标题栏 | 整页换色、标题栏跟着换、`window.json` 记 `theme=dark\|light` | ✅ 鼠标点「浅色」与键盘 Tab+Space 切「深色」均生效，`theme` 正确落盘 |
| 25 | 关于面板 | 看赞赏码 | 二维码图片正常显示（浅色/深色都可读），文案为「完全自愿、不影响功能」 | ✅ 两种主题下截图确认（`dam-about-light.png` / `dam-about-dark.png`） |
| 26 | 正常运行 | 看「下次刷新」 | 0.1 秒精度递减，每次采集到点重置 | ✅ 间隔 0.6 秒连截两图，倒计时区域像素不同；观测值 2.7 → 2.3 → 1.6 → 1.5 → 0.5 递减，`最近刷新` 每 3 秒跳一次 |
| 27 | 暂停中 | 看「下次刷新」 | 显示「暂停中」且不再倒数 | ✅ 暂停时显示「暂停中」（`#cd-unit` 后缀隐藏） |
| 28 | 浅色下 | 点右上角月亮图标 | 切到深色、图标变太阳、标题栏变深、`theme=dark` 落盘 | ✅ 单次点击 `theme` 由 light → dark，截图确认图标与配色 |
| 29 | — | 点右上角 ⓘ 图标 | 弹出关于面板（与托盘「关于」同一面板） | ✅ 截图确认，面板内含新版赞赏码 |
| 30 | 任意时刻 | 看 README 截图 | 不含主机名、不含真实会话任务文本 | ✅ 截图里主机名与「任务」列已做多遍模糊，README 加了一行说明 |
| 31 | 有 183 条数据 | 打开主界面 | 表格只出现 10 行，底栏显示「已显示 10 / 183 条」+「显示更多记录（再 30 条）」 | ✅ 截图确认 10 行 + 底栏文案 |
| 32 | 同上 | 连点「显示更多记录」 | 每次 +30（10→40→70→…），到底显示「已显示全部 N 条」且按钮消失 | ✅ 用 node + DOM 桩直接跑真实 `render()`/点击处理：rows 10 → 40 → 60，文字与按钮显隐均正确 |
| 33 | 同上 | 切换来源筛选 | 回到第一页 10 条 | ✅ 桩测试：`limit` 重置为 10 |
| 34 | 任意时刻 | 看页面最底部 | **像素风**吃豆人：平时闭嘴，豆子靠近才张嘴吃掉；大小两种像素豆子从右往左走（密度约为早期版本的两倍）；条高 ≈20px、无上下留白、左右顶到窗口两边、四边无边框、不悬浮 | ✅ 截图确认（整条 4× 放大；`getComputedStyle` 读 `.pac-strip` 为 `height:20px; position:static`，整页截图里它跟在 footer 之后、不盖最后一行） |
| 35 | 切换到深色 | 看吃豆人条 | 吃豆人保持亮黄、豆子转为暗色 | ✅ `MutationObserver` 重取 `--pac`/`--pellet`，深色截图确认 |
| 36 | 两个客户端都装了 | 看来源行右侧 | 不出现任何下载按钮 | ✅ 截图确认（本机 desktop+CLI 均在，右侧为空白） |
| 37 | 缺桌面版（桩） | 看来源行右侧 | 只出现「下载豆包桌面版」，点击 → `open_client_download({which:"desktop"})` | ✅ 桩测试断言按钮文案/`data-dl`，事件委托调用参数正确；界面渲染用临时强制缺失的构建截图确认（右侧两个按钮并排、不挤压左侧筛选） |
| 38 | 缺 CLI（桩） | 看来源行右侧 | 只出现「下载 Doubao CLI」 | ✅ 同上（桩 + 截图） |
| 39 | 只有一个来源有数据 | 看来源行 | 不给筛选按钮，显示一枚静态「桌面版 N」胶囊，右侧下载入口仍可用 | ✅ 桩测试：`hasFpill=false`，`fbar-left` 内为 `.fsingle` |
| 40 | — | 点「下载豆包桌面版」/「下载 Doubao CLI」 | 系统默认浏览器打开官方下载页 | ⚠️ 未点击实测（避免在用户机器上强制弹浏览器；实现与项目页按钮同一套 `rundll32 url.dll,FileProtocolHandler`，且 URL 由 Rust 常量写死、不接受前端任意地址） |
| 41 | 任意时刻 | 看右上角倒计时 | 形如 `下次刷新2.7秒`（无空格），右侧 `更新于 19:07:14` | ✅ CDP 读运行中 DOM：`.cd` 内为 `下次刷新0.0秒`，`更新于 19:07:14`；去掉 `.cd b` 的 `min-width`（改用 `tabular-nums`）后数字与标签贴合，且不倒计时抖动 |
| 42 | 任意时刻 | 看页面底部说明 | 不含阈值/配置项等实现细节 | ✅ footer 只剩「判定规则…」与「已知局限…」两句用户话术；「阈值在 config 中可调」已移入本文档 §14 待办 |
| 43 | 任意时刻 | 点表格某一行 | 行下方展开详情面板（任务全文 + 11 个字段），行首箭头变 `▾` | ✅ CDP 实测 `document.querySelector('#rows tr.row').click()`：`.detail-row` 出现，字段齐全，`tr.row` 仍为 10 行 |
| 44 | 已展开一行 | 等 3 秒（数据刷新） | 面板不被收起 | ✅ 桩测试 `survivesRerender=1`；运行中 3 次采集后 `.detail-row` 仍在 |
| 45 | 已展开 | 点「复制全部信息」/「复制任务」/「复制 Agent ID」 | 进剪贴板，按钮短暂显示「已复制」 | ✅ 在真实 exe 里点「复制全部信息」：按钮变「已复制」，`Get-Clipboard` 取回 `Agent: … / 来源: … / 状态: …` 全文；桩测试覆盖任务与单字段两个分支 |
| 46 | 已展开 | 点「折叠」或再点该行 | 面板收起、箭头回 `▸` | ✅ 桩测试 `afterCollapse=0`、`toggleOff=0`；运行中点击正常 |
| 47 | 窗口可见 | 点最小化（或 `ShowWindow(SW_MINIMIZE)`） | 窗口立刻隐藏到托盘，任务栏不留条目，进程与采集继续 | ✅ 探针实测：最小化后 `IsWindowVisible=false`、`IsIconic=false`、进程存活；`window.json` 的 `geom` 未被改写 |
| 48 | 已从最小化收进托盘 | 托盘左键单击 / 菜单「显示主界面」 | 窗口按原来的大小正常显示，不是「最小化空壳」 | ✅ 探针 `after tray click -> visible=True iconic=False`，截图内容完整 |

---

## 12. 实现踩坑记录

1. **Tauri 2 的 ACL 默认拒绝事件**：没有 `src-tauri/capabilities/default.json` 时，前端 `listen()` 报
   `event.listen not allowed. Permissions associated with this command: core:event:allow-listen`，
   事件全部静默失效，表现为「窗口能开但卡片永远是 0」。除 `core:default` 外要显式给 `core:event:default`。
2. **前端必须留轮询兜底**：即使事件通道正常，窗口隐藏/唤醒、WebView 挂起时也可能漏推送。
   现实现 `invoke('get_status')` 每 1.5 秒补拉，按 `tick + ts + paused` 去重，不重复重绘。
3. **先恢复几何位置再显示窗口**：窗口若先按默认尺寸可见、再被 `set_size` 调整，WebView 会因滚动锚定把内容顶到页面底部。
   故 `tauri.conf.json` 里 `visible: false`，`setup()` 中 `restore_geom()` 之后再 `show()`，并额外 `scrollTo(0,0)` 一次。
4. **sysinfo 0.33 没有 `cpu_time()`**：改用 `windows` crate 的 `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `GetProcessTimes`，FILETIME/1e7 得秒。父进程 PID 一致即归为 CLI 侧。
5. **不要用进程名判产品**：`Get-Process -Name doubao` 同时命中桌面版与 CLI（前者 18 个进程、后者 6 个），
   旧看板的「进程 25 / CPU」是混算失真值；必须按 exe 路径前缀分流。
6. **`State` 临时值不能跨 `lock()`**：`app.state::<AppState>()` 返回的 `State` 是临时值，直接 `.inner.lock()` 触发
   `E0597: borrowed value does not live long enough`；要先 `let inner = app.state::<AppState>().inner.clone();`。
7. **`FindWindow(null, 标题)` 找 Tauri 窗口不可靠**：改用 `EnumWindows` + 类名 `Tauri Window` 匹配；
   托盘窗口类名是 `tray_icon_app`，托盘图标矩形可用 `Shell_NotifyIconGetRect` 取到（本机 uID=2）。
8. **探测托盘菜单**：tray-icon 0.27 的鼠标消息走 `WM_USER_TRAYICON(6002)`，`lparam` 才是 `WM_RBUTTONUP`；
   直接 Post `WM_RBUTTONUP` 不会弹菜单。`tools\tray-probe.ps1`、`tools\tray-click.ps1` 即按此协议实现，
   可在没有真实鼠标操作的情况下回归托盘菜单（菜单是模态的，点偏只会关闭菜单，不会误触其他窗口）。
9. **横幅插入会触发滚动锚定**：`#hint` 从 `display:none` 变 `block` 时上方内容高度改变，Chromium 会把整页滚到
   「表格首行贴顶」，表现为横幅看不见、用户以为没提示。`showHint`/`hideHint` 必须记录并还原 `window.scrollY`。
10. **点击探针要先置前**：`tools\click-window.ps1` 若只 `SetCursorPos`+`mouse_event`，窗口在副屏或被其他窗口遮挡时
   点不到（第一次点击只起到激活作用）。现脚本先 `ShowWindow(SW_RESTORE)` + `SetForegroundWindow` 再点。
    多显示器环境下坐标可能为负（副屏在左侧），脚本按 `GetWindowRect` 实时换算，不要硬编码屏幕位置。
11. **切主题会闪一下**：`window.json` 只能异步 `invoke` 读，首屏 paint 时拿不到，所以 `<head>` 里先同步读
   `localStorage['dam.theme']` 兜一次，加载完再用 `load_theme()` 校准（`window.json` 为准）。
    原生标题栏必须**在 `show()` 之前** `set_theme()`，否则深色用户会先看到一下白色标题栏。
12. **硬编码色值换不了肤**：原 CSS 散着几十个十六进制色值，抽变量时要连 `.hint`/`.pill`/`.badge`/骨架屏/
    弹窗内联的 `style="color:#3d4a5a"` 一起处理，漏一个就出现「浅色底 + 浅色字」。现统一走 `.muted` 类。
13. **`backgroundColor` 是写死在配置里的**：`tauri.conf.json` 无法按用户主题变，只能取默认浅色 `#f5f7fb`，
    靠「隐藏创建 → 定主题 → show」把闪屏压到看不见。
14. **公开仓库的截图要脱敏**：界面右上角会显示主机名、表格里有真实的会话任务文本，直接截图进 README 等于外发机器名与
    项目名。截图入库前必须把主机名与「任务」列做多遍缩放模糊，并在 README 里写明「已模糊处理」。
15. **canvas 不认 CSS 变量**：吃豆人的颜色只能 `getComputedStyle` 取值后自己重绘；换主题必须监听 `<html class>` 变化
    （`MutationObserver`）再取一次，否则深色主题下吃豆人还是浅色主题的配色。
16. **分页状态不能放在重绘里**：`limit` 若在 `render()` 里重置，3 秒一次的采集会把用户「显示更多」的展开状态收回去。
    只在换筛选时重置。
17. **截长页要靠窗口，不要靠滚轮**：`PostMessage(WM_MOUSEWHEEL)` 进不了 WebView2（页面不动）；
    可行做法是把窗口临时拉高用 `PrintWindow` 抓整页，或直接滚到底再抓。窗口高度超过工作区时 Windows 会把它夹回
    工作区尺寸，所以拉高后要立刻抓图。抓完记得把窗口尺寸/位置还原（`save_geom` 只在关窗时写盘，强杀进程不会污染 `window.json`）。
18. **`PrintWindow` 的图带窗口边框**：抓下来的位图最左 8px、最底 8px 是纯黑窗口框，做文档配图时要从 `(8, y)` 开始
    裁到 `width-8`，否则图上会挂一条黑边（先采样几个像素点确认边界，别凭眼估）。
19. **"左右顶到窗口"要靠负外边距**：`body` 有 26px 左右内边距，吃豆人条用 `margin: 0 -26px -40px` 才真正贴到窗口边缘；
    同时 `body` 改 `flex column + min-height:100vh`、条上 `margin-top:auto`，内容不满一屏时才贴在窗口底边而不是浮在中间。
    试过 `position: sticky; bottom: -1px` 让它常驻视口底边，但内容超一屏时会盖住最后一行，现在就是普通文档流。
20. **只改前端文件也要让 cargo 重编**：前端资源是编译期 `generate_context!` 嵌进二进制的，`cargo` 只看文件 mtime。
    回滚文件时若用 `Copy-Item` 还原（保留了旧时间戳），cargo 会判断「没变」直接跳过，**产出的 exe 里还是错误版本的资源**。
    稳妥做法：改完/回滚后 `(Get-Item src\app.js).LastWriteTime = Get-Date`，再看 `Get-FileHash` 与上一版不同才可信。
21. **touch 也可能不够：会嵌进旧前端**。实测遇到源码里根本没有的文案（`下次刷新(秒)`）出现在界面上，`git log -S` 全无命中：
    只改 mtime 的增量编译没有重新生成前端资源快照，二进制里带着上一轮的 HTML。
    清除办法：`cargo clean -p doubao-agent-monitor` 再 `cargo build --release`（本机耗时约 6.5 分钟）；
    之后必须复核界面（截图或 CDP 读 DOM）。`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`
    启动后可用 `http://127.0.0.1:9222/json/list` + `Runtime.evaluate` 直接读运行中的 DOM，比截图肉眼判断更可靠。

---

## 13. 变更记录

| 日期 | 版本 | 内容 |
| --- | --- | --- |
| 2026-12-22 | v1.0.2 | 发版：版本号 1.0.1 → **1.0.2**（`Cargo.toml` / `tauri.conf.json` / `Cargo.lock`），关于面板读到的即为 1.0.2（已实机核对）。release 产物 6937088 字节、zip 2292788 字节；`docs/screenshot.png` 换成新界面截图；README 下载链接与版本行、`docs/install-agent-prompt.md` 的下载脚本一并指向 v1.0.2。 |
| 2026-12-22 | v1.0.2 | 「已收工」判定收紧：空闲上界 1800 秒 → **900 秒**，即空闲 ≤15 分钟算「空闲」、>15 分钟才是「已收工」（原 >30 分钟）。改的是 `monitor.rs` 的状态分支常量与界面页脚那句判定说明，卡片/筛选/排序逻辑不变。 |
| 2026-12-22 | v1.0.2 | 界面整体重做一版视觉（结构、交互、DOM 约定不变）：样式改为 Tailwind v4 编译产物，源文件 `tools/tailwind/input.css` + `tools/build-css.cmd`，`src/style.css` 只作产物提交，**运行时仍不依赖 Node**；`src/index.html` 静态结构改用工具类，`app.js` 拼出的类名（`.pill/.badge/.caret/.num-col/.detail/.hint/.opt/.modal` 等）保留为 `@layer components` 里的语义类，JS 逻辑只加了一处 `.num-col.rate`。可见变化：表格套横向滚动容器 + 表头 sticky、列宽重算（960 宽不截断）、数字列全部 `tabular-nums`、统计卡换圆角/阴影/状态色、状态胶囊与来源徽标加描边、行 hover 与展开高亮、深色模式小字对比度提亮、关于面板 2xl 圆角 + 背景虚化。窗口默认宽度 1280 → **960**，最小宽度 900 → **960**（`tauri.conf.json` 与 `persist::restore_geom` 的 `.max(960)` 同步改）。新增 `.gitignore` 条目 `tmp/`、`node_modules/`。 |
| 2026-12-22 | v1.0.2 | 主表「增速」列去掉数值左侧的条形图，只留 `x.x KB/s` 文字（没有增速时仍是 `—`）；列宽 112 → 92px 把空间还给「任务」列，CSS 里 `.bar` / `.barwrap` 两条规则与 `--bar` / `--barwrap-bg` 两个变量一并删除。同时「体积」「空闲」两列的数值与单位之间不再留空格（`266.6KB` / `35秒` / `10分` / `11.3小时`），改在 `kb()` / `idleText()` 两个格式化函数里，详情面板同源一致；「空闲」的秒/分/小时用中文单位（不用 `s`）；「增速」同样是数值紧贴单位（`12.4KB/s`）。 |
| 2026-12-21 | v1.0.2 | 新增「防止计算机进入休眠/睡眠」开关（界面「电源」行）。勾选后程序运行期间系统不进睡眠/休眠，实现为常驻线程调 `SetThreadExecutionState(ES_CONTINUOUS \| ES_SYSTEM_REQUIRED)`，取消或退出程序即撤销；**不写注册表、不改电源计划、不落盘**，进程结束（含强杀）自动失效，用户机器上无需还原任何配置。新增 `power.rs` 与 `keep_awake_state` / `keep_awake_set` 两个命令，`ExitRequested` 里兜底释放；WebView2 / `windows` crate 增加 `Win32_System_Power` feature。 |
| 2026-12-20 | v1.0.1 | 修一处数据源漏采：桌面版配置目录不再按 `Profile` 前缀过滤，改为「目录下有 `...\workspace\.sessions` 即认」。Chromium 默认配置目录叫 `Default`，旧判据会整份跳过它——本机 `Default` 109 个会话（110 个 Agent）全部不可见，恰好包括正在使用中的那个。修复后同一台机器从 188 行变为 298 行（桌面版 Default 110 + Profile 2 165 + CLI 23）。README / DEVELOPMENT / docs 的路径约定同步修正。 |
| 2026-12-20 | v1.0.0 | 首个发布版本。Rust + Tauri 2 + 系统 WebView2 的单文件便携 exe（约 6.6 MB），只读采集豆包桌面版与 Doubao CLI 两套 `.sessions`，按 trajectory 写入节奏 + 末条 role + 进程 CPU 增量推断活跃状态；托盘右键五项（开关式「显示/关闭主界面」、开始监控、暂停监控、关于、退出程序），关窗与最小化都收进通知区、任务栏不留条目，单实例、禁开机自启；暂停时窗口标题、托盘 tooltip、界面横幅三处同步，横幅内可一键恢复；浅色/深色主题（默认浅色，太阳/月亮图标切换，原生标题栏同步）与 0.1 秒刷新倒计时；关于面板含版本号、项目地址、微信赞赏码；主表默认 10 条、底栏「显示更多记录」每次 +30，点行展开详情（任务全文按需读取，可复制任务 / Agent ID / 全部信息）；来源筛选与「缺客户端」下载入口；页面底部像素风吃豆人。程序版本固定 1.0.0，不随提交自动递增。 |

---

## 14. 待办

- 状态阈值（20s / 3min / 5min / 15min）从 `monitor.rs` 抽到 `config.json`。**注意**：界面上原来那句「阈值在 config 中可调」已删除——现在阈值仍是硬编码常量，等真做成可配置再把这句话加回去。
- 补测验收 #6、#14、#18（需要构造「只有单一来源」「完全没有数据」「重启 explorer」三种环境）。
- 代码签名与安装包（暂不做，但接口位置预留）。
- 采样线程异常时的自愈策略（当前是线程内 catch 后继续 tick）。
