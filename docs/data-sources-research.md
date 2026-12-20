# 数据源调研（实测记录）

调研时间：2026-12-20，本机（Windows 11），操作者环境为豆包桌面版工作台。

本文记录「这个工具到底依赖什么、怎么判断客户端在不在、两套客户端的数据能不能一起读」的实测证据，供实现时对照。结论性需求写在 `README.md`，本文只放证据与坑。

---

## 1. 核心结论

**工具依赖的不是「装了哪个客户端」，而是「数据目录存在且有内容」。**

- 桌面版豆包和 Doubao CLI 是**两个独立产品**，各自写自己的一套 `agent_mode` 目录，互不干扰。
- 两套目录结构**完全同构**，同一套解析逻辑可以直接吃两边数据。
- 上一版 PowerShell 采集器只读了 CLI 那一套，因此看不到桌面端正在跑的 Agent（包括写这份文档的这个会话）。

---

## 2. 两套客户端对照

| 项目 | 桌面版豆包（豆包工作版） | Doubao CLI |
|---|---|---|
| 主程序 | `D:\Program Files\Doubao\app\Doubao.exe` | `%LOCALAPPDATA%\doubao_cli\app\current\doubao.exe` |
| 文件版本 | `147.0.7727.149` | 无版本信息（空） |
| 产品版本 | 注册表 `DisplayName=豆包`，`DisplayVersion=2.41.12` | npm 包 `@bytedance/doubao-cli` `2.41.1` |
| 安装方式 | Windows 安装包 + 卸载项 `D:\Program Files\Doubao\uninstall.exe`；开始菜单 `%APPDATA%\…\Programs\豆包.lnk` | 全局 npm 包，shim `%APPDATA%\npm\doubao.cmd` / `.ps1`；运行时解压到 `doubao_cli\app\current\`（含 `manifest.json`、`npm-installation.json`） |
| 数据根 | `%LOCALAPPDATA%\Doubao\User Data\<配置目录>\.doubao\agent_mode\workspace\.sessions` | `%LOCALAPPDATA%\doubao_cli\agent_mode\<数字ID>\workspace\.sessions` |
| 实测规模 | 162 个 Agent 的 `trajectory.jsonl`，最新写入 16:24:52（活跃） | 15～16 个，最新写入 16:20:36 |
| 实例数 | 本机实测 2 个：`Default` 与 `Profile 2`（见下方「配置目录命名」修正） | `8071535342****`（1 个，数字 ID 已打码） |
| 注册表卸载项位置 | `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*` | 无 |

---

## 3. 结构同构性（可直接复用解析器）

session 目录（两边一致）：

```
.sessions\<sessionId>\
├─ agents\
├─ attachments\
├─ memory\
└─ board.md          # 约 272～273 B
```

Agent 目录（两边一致）：

```
agents\<agentId>\system\
├─ assignment.md     # 首两行固定为 "# Assignment" / "- Agent ID: ..." / "- Role: main"
├─ trajectory.jsonl  # append-only，采集器唯一进度信号
├─ poll-monitors\
└─ tool-results\
```

实测抽样：CLI 侧 `assignment.md` 1513 B / `trajectory.jsonl` 167 KB；桌面侧 756 B / 11.9 KB～1.19 MB。
头部字段完全同形，`Role:` 与「需求」段落解析可共用。

**session id 交集实测为 0**（CLI 16 个 vs 桌面 162 个），但 id 是 17 位数字、由各自产品生成，不保证未来不撞码。主键因此必须是 `(source, sessionId, agentId)`。

---

## 4. 探测客户端时踩到的坑

1. **`InstallLocation` 是空的**。注册表项只有 `DisplayName` / `DisplayVersion` / `DisplayIcon` / `UninstallString`，没有安装路径字段。可行做法：从 `DisplayIcon`（`"D:\Program Files\Doubao\icon.ico"`）或 `UninstallString` 反推。
2. **可能装在非系统盘**。实测有机器把豆包装在 `D:` 盘，任何硬编码 `C:\Program Files` 的探测都会扑空。
3. **三套版本号不同源**：exe 文件版本 `147.0.7727.149`、注册表 `2.41.12`、CLI npm 包 `2.41.1`。**不能用版本号判断兼容性**，只能用目录结构判断。
4. **进程名撞车**。Windows 进程名不区分大小写，`Get-Process -Name doubao` 实测同时命中：
   - 桌面版 `Doubao.exe` 18 个进程，CPU 累计 10 583 s
   - CLI `doubao.exe` 6 个进程，CPU 累计 889 s
   - 另有 `doubao_mcp_helper.exe`
   
   上一版看板显示「进程 25、CPU/采 X s」，是把两个产品混在一起算的，**指标失真**。新实现必须按进程 `Path` 分流。
5. **`doubao://` 协议不能用来定位主程序**。它指向 `%LOCALAPPDATA%\DoubaoLinkRouter\bin\2.41.12\DoubaoLinkRouter.exe`（独立的链接路由器），不是 `Doubao.exe`。
6. **没有客户端标识文件**。`agent_mode` 与 session 目录里没有 JSON 元数据标记「这是谁写的」，来源只能靠**枚举哪条根路径**来判定。

---

## 5. 探测算法（分层，强判据优先）

| 层级 | 判据 | 位置 | 处理 |
|---|---|---|---|
| **L0 数据可用** | 存在 `*\agents\*\system\trajectory.jsonl` | 桌面：`%LOCALAPPDATA%\Doubao\User Data\*\.doubao\agent_mode\workspace\.sessions`<br>CLI：`%LOCALAPPDATA%\doubao_cli\agent_mode\*\workspace\.sessions` | 注册为数据源，正常采集 |
| **L1 已安装未产生数据** | 运行时目录存在但无 agent | `%LOCALAPPDATA%\Doubao\User Data\*`；`doubao_cli\app\current\doubao.exe`；`%APPDATA%\npm\node_modules\@bytedance\doubao-cli\package.json` | 登记为「空源」，提示「检测到客户端，请先跑一次 Agent」 |
| **L2 仅安装未启动** | 注册表 HKCU 卸载项 `DisplayName≈豆包`；开始菜单 `豆包.lnk`；`HKCU\Software\Classes\doubao` | 同上 | 引导「请先启动豆包并进入办公模式」 |
| **L3 都没有** | — | — | 引导页 + 允许手动指定根目录 |

- L2 仅作辅助：绿色版/便携版可能没有任何注册表痕迹。
- 遍历必须是「`User Data` 下所有配置目录 × 多个 `agent_mode\<id>`」的笛卡尔积，不能只取最新一个。

> **配置目录命名（2026-12-20 修正）**：本机 `User Data` 下同时存在 `Default` 和 `Profile 2`，会话分别 109 / 164 个。Chromium 的默认配置目录就叫 `Default`，**不以 `Profile` 开头**；早期按 `Profile*` 过滤会整份漏掉 `Default`，导致跑在默认配置里的会话完全不可见。判据改为「子目录下是否存在 `...\workspace\.sessions`」，与目录名无关。
- 用户手动指定的根目录写入 `config.json` 并在下次启动时优先使用。

---

## 6. 对实现的影响

- 数据源是一个**列表**，每项带 `kind`（Desktop / Cli）、`label`（`桌面版 · Default` / `桌面版 · Profile 2`）、`rootPath`。
- 每条 Agent 记录带 `source` 与 `sourceKey`，主键用三元组。
- CPU 指标按进程路径拆成两段（桌面 / CLI），不再混算。
- 首次全量扫描 178 个 `trajectory.jsonl`（含 1.2 MB 大文件）需在后台线程完成，首帧先出骨架屏。

---

## 7. 复现命令（可重跑验证）

```powershell
# 两套数据根
$cli  = "$env:LOCALAPPDATA\doubao_cli\agent_mode"
$desk = "$env:LOCALAPPDATA\Doubao\User Data"

# 各自有多少 Agent 的 trajectory
(Get-ChildItem "$cli\*\workspace\.sessions\*\agents\*\system\trajectory.jsonl").Count
(Get-ChildItem "$desk\*\.doubao\agent_mode\workspace\.sessions\*\agents\*\system\trajectory.jsonl").Count

# 进程按路径分流（名字不区分大小写，必须看 Path）
Get-Process -Name doubao* | Where-Object Path |
  Group-Object { if($_.Path -like '*doubao_cli\*'){'CLI'} elseif($_.Path -like '*\Doubao\*'){'Desktop'} else {'Other'} } |
  Select-Object Name, Count, @{n='CPU';e={($_.Group | Measure-Object CPU -Sum).Sum}}

# 注册表里的安装信息（注意 InstallLocation 为空）
Get-ItemProperty "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*" |
  Where-Object DisplayName -match '豆包|Doubao' |
  Select-Object DisplayName, DisplayVersion, DisplayIcon, UninstallString
```
