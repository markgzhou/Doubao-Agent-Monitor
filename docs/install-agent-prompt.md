# 豆包 Agent 监控 安装指南（面向 AI Agent）

> 本文供 AI Agent 协助用户在 Windows 上装好并打开「豆包 Agent 监控」。
> 一句话任务：**下载 → 解压到桌面 → 启动**。用户遇到问题由 Agent 排查，需要人点的地方（登录飞书、SmartScreen 放行）交给用户点。

***

## 一、简介

「豆包 Agent 监控」是一个 Windows 免安装小工具：一眼看清本机有几个豆包 Agent 在干活、各自在做什么、谁已经收工。

- 交付形态是**单个 exe**（压缩包里就这一个文件），不需要安装程序，不需要管理员权限，不弹 UAC。
- 只读本机豆包自己写的会话记录，**不改、不移、不删豆包的任何文件**；程序不联网，不上传数据。
- 卸载 = 托盘「退出程序」，删掉桌面的 exe 和 `%LOCALAPPDATA%\DoubaoAgentMonitor` 目录。

只支持 **Windows 10 / 11，64 位**；没有 macOS、Linux、ARM64 版本。

***

## 二、先判断从哪里下载

两个下载源，内容相同。国内走飞书，速度快；境外走 GitHub。

Agent 先查一下出口 IP：

```powershell
try { $loc = ((curl.exe -s -m 8 https://myip.ipip.net/json | ConvertFrom-Json).data.location -join ' ') } catch { $loc = '' }
$loc            # 输出示例：「中国 北京 北京  移动」／「美国 加州 洛杉矶 …」
$loc -like '*中国*'   # True = 中国大陆
```

| 判断结果 | 用哪个源 |
| --- | --- |
| 输出含「中国」 | **A. 飞书**（用户已设为公开，速度快） |
| 其它国家/地区 | **B. GitHub Releases** |
| 查询失败、超时、输出为空 | 先试 **A. 飞书**；A 下不动再换 **B**。两个都慢就让用户自己用浏览器打开任一链接下载，Agent 接手解压和启动 |

### A. 飞书（中国大陆首选）

链接：<https://my.feishu.cn/file/CLB6bzXVRoqTJzxTEijcBjCBnDf?from=from_copylink>

用浏览器打开下载，**不要用 curl 硬拉**（飞书会跳登录页，直接请求只会拿到 HTML）。

- 浏览器里已登录飞书 → 打开链接就能直接点下载。
- 出现登录页或提示无权限 → 请用户扫码登录后下载，并说明「这个链接是公开分享的，登录一下就能下」。
- 用户嫌麻烦，也可以让他把已有的 `DoubaoAgentMonitor.zip` / `DoubaoAgentMonitor.exe` 直接拖到桌面，Agent 跳过下载继续下一步。

### B. GitHub Releases

```powershell
$zip = Join-Path $env:TEMP 'DoubaoAgentMonitor.zip'
curl.exe -L --retry 3 --retry-delay 2 -o $zip "https://github.com/markgzhou/Doubao-Agent-Monitor/releases/download/v1.0.1/DoubaoAgentMonitor.zip"
(Get-Item $zip).Length    # 约 2284555 字节（2.2 MB）
```

- 文件只有几百字节 / 几 KB，说明拿到的是错误页不是压缩包，删掉重下。
- 下载页：<https://github.com/markgzhou/Doubao-Agent-Monitor/releases>

***

## 三、解压到桌面并启动

桌面路径可能是 OneDrive 重定向或中文「桌面」，用系统 API 解析，别拼 `%USERPROFILE%\Desktop`：

```powershell
$desktop = [Environment]::GetFolderPath('Desktop')
if (-not (Test-Path -LiteralPath $desktop)) { $desktop = Join-Path $env:USERPROFILE 'Desktop' }
$desktop
```

压缩包根目录里就是 `DoubaoAgentMonitor.exe`，解压到桌面即得一个 exe，不会多出一层文件夹：

```powershell
# 走 B：直接用刚下载的 $zip
Expand-Archive -LiteralPath $zip -DestinationPath $desktop -Force

# 走 A：先找到浏览器下载的文件（一般在「下载」目录），确认拿到的是 zip 再解压
Get-ChildItem -LiteralPath (Join-Path $env:USERPROFILE 'Downloads') -Filter 'DoubaoAgentMonitor*' |
  Sort-Object LastWriteTime -Descending | Select-Object -First 3 Name, Length, LastWriteTime
```

确认桌面上有 exe：

```powershell
Test-Path -LiteralPath (Join-Path $desktop 'DoubaoAgentMonitor.exe')
```

返回 `True` 就启动：

```powershell
Start-Process -FilePath (Join-Path $desktop 'DoubaoAgentMonitor.exe')
```

- **不要加 `-Wait`**，程序常驻托盘，加了会一直挂着。
- 不需要提权，普通权限启动即可。

确认真的起来了：

```powershell
Start-Sleep -Seconds 5
Get-Process -Name DoubaoAgentMonitor -ErrorAction SilentlyContinue | Select-Object Id, StartTime
```

进程在跑就算成功。然后告诉用户三句话，免得他以为没打开：

1. 图标在右下角通知区（绿色圆点），Win11 可能被折叠进 `^`，拖出来即可。
2. 关窗口、点最小化都**不会退出**，只是收进托盘；真正退出要右键托盘图标 →「退出程序」。
3. 界面暂时没数据是正常的：本机要装过豆包客户端（桌面版或 Doubao CLI）并跑过一次 Agent 才有数据；缺哪个，界面「来源」行右侧会出现对应下载按钮。

***

## 四、常见问题

| 现象 | Agent 处理方式 |
| --- | --- |
| 飞书链接要求登录 / 提示无权限 | 请用户扫码登录后再下载；用户不愿意登录就改用 GitHub 源，或让用户手动下载后拖到桌面。 |
| GitHub 下载超时或被重置 | 重试 2–3 次；仍失败就换飞书源，或请用户用浏览器打开 release 页手动下载。 |
| 下载下来不是压缩包（几百字节、是网页） | 删除重下；反复出现就改用另一个源或浏览器手动下载。 |
| 解压报「压缩包损坏」 | 文件没下完整。删除后重下一次；也能让用户从另一个源重下。 |
| 桌面路径找不到 | 按第三节的兜底逻辑换 `$env:USERPROFILE\Desktop`；再不行就问用户想放哪个目录。 |
| 覆盖 / 解压时提示文件被占用 | 旧版本还在跑。请用户托盘右键「退出程序」再重试；不要用 `Stop-Process -Force` 强杀。 |
| 双击提示「Windows 已保护你的电脑」「未知发布者」 | 程序未做代码签名，属预期。告诉用户点「更多信息 → 仍要运行」；**不要**教用户关 SmartScreen、改执行策略或加信任路径。 |
| 启动后看不到窗口 | 可能只在托盘。先查进程在不在；在跑就看右下角 `^`。进程不在，读 `%LOCALAPPDATA%\DoubaoAgentMonitor\logs\app.log` 末尾几行。 |
| 窗口白屏 / 一闪就没 | 多半缺 Microsoft Edge WebView2 运行时（Win11 自带，Win10 一般随 Edge 已装）。指引用户从微软官网安装后重开，并把 `app.log` 内容原样给他。 |
| 杀软报毒 / 把 exe 隔离 | 不指导关闭防护或加白名单。说明文件来自作者官方发布，由用户自行判断；用户不放心就停止并删除文件。 |
| 界面里一条数据都没有 | 不是装失败。引导用户先跑一次豆包 Agent；缺客户端就点界面上的下载按钮，装完 20 秒内自动复检。 |
| 第二次双击 exe 没反应 | 单实例设计，第二次只是把已有窗口叫到前面，正常。 |
| 用户要卸载 | 托盘「退出程序」→ 删桌面 exe → 删 `%LOCALAPPDATA%\DoubaoAgentMonitor`。没有注册表项、服务、启动项。 |

***

## 五、Agent 行为边界

- 只从这两个源取文件（飞书分享、GitHub Releases），**不用网盘转载、第三方镜像、别人发来的 exe**。
- **不改系统安全设置**：不关 SmartScreen、不关 Defender、不改执行策略、不动 UAC。需要人点就让用户点。
- **不加开机自启**：不写 `Run` 键、不放启动文件夹、不建计划任务。
- **不碰豆包的数据**：不删、不改 `%LOCALAPPDATA%\Doubao` 下任何内容；本程序自己的 `%LOCALAPPDATA%\DoubaoAgentMonitor` 也不要替用户清。
- **不用强杀**：结束程序走托盘「退出程序」，不主动 `Stop-Process -Force`。
- **不夸大结论**：进程在跑才说「已启动」；界面没数据不能说「装失败了」，只下载成功也不能说「装好了」。

***

## 参考

- 项目主页：<https://github.com/markgzhou/Doubao-Agent-Monitor>
- 下载页：<https://github.com/markgzhou/Doubao-Agent-Monitor/releases>
- 问题反馈：<https://github.com/markgzhou/Doubao-Agent-Monitor/issues>
