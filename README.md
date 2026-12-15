# SPT 模组管理器 · SPT Mod Manager

在一个简体中文桌面应用里安装 SPT 模组、管理 Fika 双端目录，并按顺序启动服务端、Headless 和游戏启动器。只玩单机时，设置主端目录即可。

**[下载最新版](https://github.com/reaherxiebly/SPTModManager/releases/latest)** · [使用手册](docs/FEATURES.md) · [更新记录](docs/changelog/) · [反馈问题](https://github.com/reaherxiebly/SPTModManager/issues/new/choose)

![SPT 模组管理器概览与启动界面](docs/images/01-overview.png)

## 下载与安装

适用于 **Windows 10 / 11 x64**，主要支持 SPT 4.1.x，兼容 4.0.x。运行需要 WebView2，无需安装 Node.js 或 Rust。请自行准备正版《逃离塔科夫》。发布包不包含游戏文件、SPT 或第三方模组。

| v2.18.0 | 适用场景 | 如何使用 |
| --- | --- | --- |
| [安装版 EXE](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.18.0/SPTModManager-2.18.0-windows-x64-setup.exe) | 日常使用 | 运行安装程序，按提示完成安装 |
| [便携版 ZIP](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.18.0/SPTModManager-2.18.0-windows-x64-portable.zip) | 想把配置和程序放在一起 | 解压整个文件夹，双击 `SPT模组管理器.exe` |

从旧便携版升级时，退出管理器并备份原来的 `data` 文件夹，再替换主程序。可用 [SHA-256 校验文件](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.18.0/SHA256SUMS.txt) 核对下载内容。

## 第一次使用

可下载 [中文快速入门 TXT](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.18.0/QuickStart-zh-CN.txt) 离线查看。GitHub 自动生成的 `Source code` 压缩包仅包含源码，运行程序请选上表中的 EXE 或 ZIP。

1. 在「安装 SPT」选择「已装好 SPT」并指定游戏目录。尚未安装的用户可以跟随向导完成安装。
2. 如果使用 Fika Headless，在「Fika 联机」页指定独立的 Fika 端目录，启动前在「概览 / 启动」勾选「启动 Fika Headless」。管理模组前请关闭游戏、服务端和启动器。
3. 在「模组安装」拖入压缩包或 DLL，也可以从「在线模组库」选择版本并检查前置依赖。
4. 在「模组管理」选择目标目录，核对已开启的组件。回到「概览 / 启动」，点击「一键启动游戏」。

## 在线下载模组

打开「在线模组库」，按主端的 SPT 版本筛选并搜索模组。使用 Fika 时可勾选「仅 Fika 兼容」。安装前请核对模组作者列出的前置依赖和安装目录。

**无需创建或填写 API Key。** 管理器通过 [Forge 公开 API](https://sp-mod.com/developers) 查询版本，再从作者提供的链接下载文件。第三方文件站可能有单独的访问限制。

如果能搜索但下载失败，先检查「设置 → 网络与下载」。也可以从作者页面手动下载压缩包，拖入「模组安装」并确认目标目录。反馈问题时请勿粘贴带令牌的下载链接。

## 双端模组管理

主端和 Fika 各有服务端与客户端两个标签。每个标签显示已开启和已安装的组件数。可逐项开启、关闭或卸载插件和预补丁。关闭会保留文件，卸载手动安装的组件前请先备份对应文件夹。

![模组管理中的客户端插件与状态](docs/images/13-mods-main-client.png)

**Headless 健康检查**会核对启动文件、配置和最近一次启动日志。只有 Fika 明确拒绝托管且能唯一匹配的客户端插件才可勾选禁用。显示「上次启动已连接」说明日志中有成功记录，当前在线状态需要另外确认。详见 [v2.14.3 更新说明](docs/changelog/v2.14.3.md)。

<details>
<summary>更多界面预览</summary>

![安装 SPT](docs/images/02-spt-install.png)
![本地模组安装](docs/images/03-mod-install.png)
![在线模组库](docs/images/04-forge-library.png)
![社区汉化](docs/images/05-localization.png)
![Fika 客户端](docs/images/15-mods-fika-client.png)

</details>

## 开发与反馈

应用使用 Tauri 2、Rust 和 Material 3 Web 组件。在 Windows 上安装 Node.js、Rust stable、MSVC C++ 构建工具和 WebView2 后，从项目根目录运行以下命令。

```powershell
npm ci
npm run dev
```

[构建和测试](docs/DEVELOPMENT.md) · [界面设计](docs/MATERIAL_DESIGN.md) · [第三方前端组件声明](docs/THIRD_PARTY.md) · [Fika 官方文档](https://wiki.project-fika.com/)

遇到问题时，请在 [Issues](https://github.com/reaherxiebly/SPTModManager/issues) 附上管理器、SPT 和 Fika 版本以及复现步骤。提交日志前请移除个人路径、IP、账号标识和令牌。
