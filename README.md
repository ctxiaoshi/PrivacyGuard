# PrivacyGuard 窗口隐私保护

适用于 Windows 10 / 11 x64 的 Rust 托盘工具。临时离开屏幕、演示或有人走近时，可以快速隐藏正在使用的窗口。若他人能操作你的电脑，请使用 **Win + L** 锁定 Windows 会话。

## 安装与使用

下载并运行 [PrivacyGuard-Setup.exe](https://github.com/ctxiaoshi/PrivacyGuard/releases/latest/download/PrivacyGuard-Setup.exe)，输入两次 6 至 12 位数字 PIN。可以修改快捷键并选择登录时自动启动。点击「安装并启动」，程序会在当前账户的开始菜单建立快捷方式，托盘显示锁图标。当前构建未签名。

| 安装与快捷键 | 选择窗口并解锁 |
| --- | --- |
| ![设置 PIN 和快捷键](docs/Setup.png) | ![单独解锁窗口的示例](docs/Unlock.png) |

| 操作 | 默认方式 |
| --- | --- |
| 隐藏当前窗口及其可见的从属窗口 | Alt + Z |
| 查看锁定列表，选中一项后输入 PIN 单独解锁 | Alt + X 或左键单击任务栏通知区域的锁图标 |
| 一次恢复全部锁定窗口 | 右键托盘图标，选择「解锁全部窗口」并输入 PIN |
| 取消解锁，保持隐藏 | Esc |
| 更改快捷键、PIN 或登录启动选项 | 右键托盘图标，选择「设置」并验证 PIN |
| 退出 | 先解锁全部窗口，再从托盘菜单选择「退出」，输入 PIN 确认 |

列表按锁定时间从新到旧排列，仅展示应用名和时间，不展示文档标题或缩略图。每次按下 Alt + Z 形成一个列表项，主窗口与所属弹窗一起恢复。同一个应用的独立窗口可以分别锁定和恢复。

设置对话框打开时暂停全局热键。点击快捷键框，按下包含 Ctrl 或 Alt 的字母、数字或 F1 至 F11 组合即可替换。会检查系统全局热键冲突，应用内部快捷键需自行避开。

从 0.1 版升级时，先从托盘退出旧版，再运行新版安装程序。原 PIN 和自定义快捷键会保留，旧版的默认组合会切换到 Alt + Z 和 Alt + X。

## 使用边界

- 锁定只隐藏选中的现有窗口。应用仍然运行，声音、通知、新建窗口、其他独立窗口、已有截图或预览可能暴露信息。重新显示原窗口时程序会尽快再次隐藏，可能短暂闪现。
- [Windows 的窗口权限限制](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setpropw)会阻止普通进程操作权限更高的窗口。桌面、任务栏、部分系统界面及不响应的程序可能无法锁定。首次使用可在不含隐私内容的窗口上尝试，确认隐藏后再离开。
- 本工具用于防旁观。退出 PIN 仅约束应用内操作，无法阻止 [Windows 强制终止进程](https://learn.microsoft.com/zh-cn/windows/win32/procthread/terminating-a-process)。本工具停止运行后无法继续监控窗口。其他程序可能重新显示窗口或更改本机设置。若本工具意外退出，可从开始菜单重新启动，程序会查找仍带有锁定标记的窗口。应用已关闭的窗口无法恢复。
- 没有云端账户、找回 PIN 或通用解锁码。请牢记 PIN。修改 PIN 或卸载都需要原 PIN。卸载时先解锁、退出，再使用 Windows 设置中的「已安装的应用」。

## 本地数据

安装位置为 `%LOCALAPPDATA%\Programs\PrivacyGuard\PrivacyGuard.exe`，设置保存在 `HKCU\Software\PrivacyGuard`。不记录窗口标题或内容。PIN 使用随机盐和 600,000 次迭代的 PBKDF2-HMAC-SHA256 校验，再由 Windows DPAPI 按当前用户保护校验数据。连续输错 5 次后等待 30 秒，后续错误逐步延长到 5 分钟。可参考 [OWASP 参数说明](https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html) 与 [Microsoft DPAPI 说明](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)。

## 从源码构建

使用 Rust stable MSVC x64、Visual Studio C++ Build Tools 和 Windows SDK，在项目根目录的 PowerShell 中运行下列命令。

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\package.ps1
```

打包脚本静态链接 C 运行库，输出到 dist 目录。测试需要交互式 Windows 桌面、临时注册全局热键和注册表事务权限。安装模拟使用项目内独立目录及回滚事务。设置 PG_RENDER=1 后运行 native_forms 测试可在 target 目录生成测试界面位图。

## 许可证

本项目采用 [MIT + No Claude（MITNC-1.0）](LICENSE)。除第 2 条列明的 Anthropic 及其他被排除方外，其他用户可以商用。再分发时请保留版权声明和完整许可条款，包括第 2 条的限制。
