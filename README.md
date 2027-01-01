# SPT 模组管理器 · SPT Mod Manager

在一个简体中文桌面应用里安装 SPT 模组、管理 Fika 双端目录，并按顺序启动服务端、Headless 和游戏启动器。只玩单机时，设置主端目录即可。

**[下载最新版](https://github.com/reaherxiebly/SPTModManager/releases/latest)** · [使用手册](docs/FEATURES.md) · [更新记录](docs/changelog/) · [反馈问题](https://github.com/reaherxiebly/SPTModManager/issues/new/choose)

![SPT 模组管理器启动页](docs/images/ui-launch.png)

## 下载与安装

适用于 **Windows 10 / 11 x64**，支持 SPT 5.0.x、4.1.x 和 4.0.x。运行需要 WebView2，无需安装 Node.js 或 Rust。请自行准备正版《逃离塔科夫》。发布包不包含游戏文件、SPT 或第三方模组。

| v2.28.0 | 适用场景 | 如何使用 |
| --- | --- | --- |
| [安装版 EXE](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.28.0/SPTModManager-2.28.0-windows-x64-setup.exe) | 日常使用 | 运行安装程序，按提示完成安装 |
| [便携版 ZIP](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.28.0/SPTModManager-2.28.0-windows-x64-portable.zip) | 想把配置和程序放在一起 | 解压整个文件夹，双击 `SPT模组管理器.exe` |

从旧便携版升级时，退出管理器并备份原来的 `data` 文件夹，再替换主程序。可用 [SHA-256 校验文件](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.28.0/SHA256SUMS.txt) 核对下载内容。

## 第一次使用

可下载 [中文快速入门 TXT](https://github.com/reaherxiebly/SPTModManager/releases/download/v2.28.0/QuickStart-zh-CN.txt) 离线查看。GitHub 自动生成的 `Source code` 压缩包仅包含源码，运行程序请选上表中的 EXE 或 ZIP。

1. 第一次打开时，「启动」页会提示还没有 SPT：已经装好的点「我已经装好了」，在本机查找或手动选择游戏目录；还没装的点「安装 SPT」跟随向导完成。
2. 如果使用 Fika Headless，在「联机」页指定独立的 Fika 端目录，再在「启动」页打开「同时启动 Headless」。服务器放在另一台电脑上时，那台也装一个管理器并选「只当服务器」，自己这台在「联机」页选「别的电脑」并填地址。管理模组前请关闭游戏、服务端和启动器。
3. 把压缩包或 DLL 拖进窗口任意位置，或者在「模组 → 压缩包」里批量安装；也可以从「模组库」选择版本并检查前置依赖。
4. 在「模组 → 已安装」核对主端和 Fika 端已开启的组件，回到「启动」页点击「启动游戏」。

## 在线下载模组

打开「模组库」，按主端的 SPT 版本筛选并搜索模组。使用 Fika 时可勾选「仅 Fika 兼容」。安装前请核对模组作者列出的前置依赖和安装目录。

**无需创建或填写 API Key。** 管理器通过 [Forge 公开 API](https://sp-mod.com/developers) 查询版本，再从作者提供的链接下载文件。第三方文件站可能有单独的访问限制。

如果能搜索但下载失败，先检查「设置 → 网络与下载」。也可以从作者页面手动下载压缩包，拖进管理器窗口并确认安装到哪一端。反馈问题时请勿粘贴带令牌的下载链接。

## 更新模组

「模组」页右上角的「检查更新」会列出适配当前 SPT 的新版本，可以逐个更新，也可以勾选后一起更新。只支持其他 SPT 系列的新版本会单独列出，不会装上去。

从模组库安装的模组可以直接检查。自己下载或手动放进去的模组，先点开它，关联到 Forge 上对应的模组或作者的 GitHub 项目，之后就能一样检查和更新。GitHub 上没写适配哪个 SPT 的新版本会先问你，不会自动装。想让某个模组自动更新，打开它的「自动更新」开关即可。

## 更新 SPT 和存档

有新的 SPT 正式版时，启动页会提示一次，管理器不会自动更新。「版本」页可以直接把补丁（例如 4.1.5 到 4.1.7）更新进现在的目录，存档、模组和联机地址都留着，也能退回去；大版本（例如 5.0）会另外装一套，再把存档和模组分别带过去。没有新版的模组可以先留着、关掉、找替代，或者等作者更新后再装。

启动页显示战绩和每一局的详情，数据从存档读取，不会修改存档。

「存档」页默认只列正在用的存档，没在用的和 Headless 的可以展开查看。可以检查和修复会让服务端读不出来的问题，也可以把旧目录的存档带到新版。修改前自动备份，旧目录不会改动。

用 Fika 联机时，同一个存档在主端和 Fika 端各放一份，每次玩完自动同步。不联机时从主端启动就能接着玩，不用新建存档；只有两边都单独玩过时，才会问你保留哪一份。删掉的存档先放进回收站，可以恢复。

## 双端模组管理

「模组」页把主端和 Fika 端的开关放在同一张表里。点开一行，可以按服务端、客户端、预补丁分别开启、关闭或卸载，也可以修改兼容版本。开关点下立即生效，几秒内可以撤销。关闭会保留文件，卸载手动安装的组件前请先备份对应文件夹。

勾选几个模组可以一起开启、关闭、更新或卸载。常在「单机」和「联机」之间换着玩的，在「模组 → 方案」里各存一套开关，以后一次换过去；怀疑是模组的问题时，也可以先全部关闭，再恢复原样。

![模组页：主端和 Fika 端的开关与组件详情](docs/images/ui-mods.png)

「联机」页的 **Headless 健康检查**会核对启动文件、配置和最近一次启动日志。只有 Fika 明确拒绝托管且能唯一匹配的客户端插件才可勾选禁用。显示「最近一次启动已经连接」说明日志中有成功记录，当前在线状态需要另外确认。详见 [v2.14.3 更新说明](docs/changelog/v2.14.3.md)。

<details>
<summary>更多界面预览</summary>

![安装 SPT](docs/images/ui-setup.png)
![压缩包批量安装](docs/images/ui-mods-archives.png)
![模组库](docs/images/ui-library.png)
![汉化](docs/images/ui-localization.png)
![联机](docs/images/ui-fika.png)
![设置](docs/images/ui-settings.png)

</details>

## 开发与反馈

应用使用 Tauri 2 和 Rust，界面是不依赖框架的原生 HTML / CSS / JavaScript。在 Windows 上安装 Node.js、Rust stable、MSVC C++ 构建工具和 WebView2 后，从项目根目录运行以下命令。

```powershell
npm ci
npm run dev
```

[构建和测试](docs/DEVELOPMENT.md) · [功能开发流程](docs/WORKFLOW.md) · [Fika 官方文档](https://wiki.project-fika.com/)

遇到问题时，请在 [Issues](https://github.com/reaherxiebly/SPTModManager/issues) 附上管理器、SPT 和 Fika 版本以及复现步骤。提交日志前请移除个人路径、IP、账号标识和令牌。
