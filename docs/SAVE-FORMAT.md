# SPT 存档格式与升级

「存档」页的判断和修改都按这里写的规则做。结论来自 SPT 服务端的公开源码（4.0.x、4.1.0–4.1.7、5.0.0 和 5.0 开发分支），并用 4.1.5 和 5.0.0 的真实服务端验证过。官方以后改了格式，先改这份文档，再改 `savefile.rs` / `saves.rs`。

## 文件在哪

- SPT 4.x、5.x：`<游戏目录>\SPT_Runtime\user\profiles\<24 位编号>.json`（也可能在 `SPT\` 下）。
- SPT 3.x：`<游戏目录>\user\profiles\`。
- 服务端自己的备份在 `user\profiles\backups\`，管理器的备份在 `<数据目录>\profile-backups\<端>\`。
- 服务端启动时把全部存档读进内存，运行中定期写回。**服务端开着的时候改文件没有用**，会被旧内容覆盖。

## 哪个存档是真的

存档只由服务端读写，游戏客户端不碰。所以**游戏连哪个服务端，进度就在哪个服务端的 `user\profiles` 里**，和游戏装在哪个目录无关。判断写在 `save_owner.rs`，依据是 Fika 服务端、Fika 客户端和 SPT 启动器的公开源码（2026-12-23 核对）。

| 情况 | 真正的存档在哪 |
|---|---|
| 不用 Fika | 主端 |
| 有 Fika 端，服务端从 Fika 端启动 | Fika 端。主端里的是以前留下的，编号相同也不会同步 |
| 用主端的服务端开 Fika | 主端。Headless 的存档也在主端 |
| 服务端在别的电脑上 | 那台电脑的 `user\profiles`，本机没有 |

- **多个玩家**：一个服务端上每个账号一个文件，都是有效存档，用角色名和编号区分。
- **Headless 的存档**：`characters.pmc.Info.MemberCategory` 等于 128（UnitTest）。现在的 Fika 服务端就是这样认的（`IsHeadlessProfile`）。旧版看密码 `fika-headless` / `fika-dedicated`；还没有角色时看账号名 `headless_<24 位编号>`。玩家自己起名 headless_xxx 不算。
- **上次连的是哪台服务端**：看客户端 `Logs\log_*` 里最近一次有回应的 backend 日志，用的哪个存档看 application 日志的 `SelectProfile`。地址不是本机时只作提示；本机的存档打过对局就照常列出，不会因此藏起来。
- **Fika 的「下载档案」**：游戏里点了以后，会在客户端的 `user\fika\<编号>\` 存一份副本。它不参与游戏，管理器不列出。

## 主要字段

| 路径 | 含义 |
|---|---|
| `info` | 账号：`id` 存档编号、`username` 账号名、`edition` 版本、`wipe` 为真表示等待重置 |
| `spt.version` | 最后由哪个 SPT 写入。换算以后要到玩家登录才更新 |
| `spt.migrations` | 执行过的换算。名字以 400、410、500 结尾的，说明已经是那个版本的写法 |
| `spt.mods` | 用这个存档玩过的服务端模组 |
| `characters.pmc.Info` | 昵称、阵营、等级 `Level`、总经验 `Experience` |
| `characters.pmc.Inventory` | `items` 是平铺的物品列表，`equipment`、`stash` 等是最外层容器的编号 |
| `…items[]` | `_id` 编号、`_tpl` 物品种类、`parentId` 装在哪件里、`slotId` 位置、`upd.StackObjectsCount` 数量（没有就是 1，合法） |
| `characters.pmc.Quests` | `qid` 任务、`status`：0 未解锁、1 可接、2 进行中、3 可提交、4 完成、5 失败 |
| `characters.pmc.TaskConditionCounters` | 任务计数，`sourceId` 是所属任务 |
| `characters.pmc.TradersInfo` | 每个商人的好感 `standing`、等级 `loyaltyLevel`、累计消费 `salesSum` |
| `characters.pmc.Hideout.Areas` | 藏身处区域、等级和插槽里的物品 |
| `characters.pmc.RepeatableQuests` | 每日、每周任务，`traderId` 是发布的商人 |
| `characters.scav` | scav 角色 |
| `customisationUnlocks` | 买过的衣服、藏身处装修 |
| `dialogues` | 邮件。附件在 `messages[].items.data`，过期会被删除 |
| `userbuilds`、`insurance`、`traderPurchases` | 预设、保险、购买记录 |
| `disabledModdedContent` | 4.1.7 和 5.0 起：没装的模组的内容收在这里 |

## 升级时发生什么

服务端第一次读取旧存档时自带换算，最早支持 3.10，不支持降级。管理器**不重复实现这些换算**，只在前面把会让服务端拒绝读取的地方处理好，换算完再核对。

| 跨过 | 服务端做的换算 |
|---|---|
| 4.0 | 衣服解锁换成 `customisationUnlocks`，身上的衣服换回默认；语音移到 `Customization.Voice`；补 `Hideout.Seed`；购买限制、受害者记录、生产时间换写法；删掉明文密码 |
| 4.1 | 补齐威望记录、修正聊天机器人编号；另有修正头像、语音、口袋、数量的步骤，任何版本都可能执行 |
| 5.0 | 经验按新的等级表换算（等级和这一级的进度不变）、商人好感按完成过的任务重算；补通行证、剧情、地图解锁；任务物品移到单独的仓库；威望按模式分开 |

- 5.0 的经验换算只能做一次，靠 `ConvertLegacyProgress500` 判断，所以 `spt.migrations` 不能改。早期的 5.0 测试版没有这一步，直接带存档过去会丢进度；管理器会检查服务端程序里有没有，没有就不让带。
- 官方的说法：只升级最后一位版本号可以直接用旧存档；跨系列升级时没装过模组的存档「可能」能用，装过模组的建议新建。所以管理器始终保留旧目录里的存档，换算后逐项核对。

## 模组的影响

模组加的物品、衣服、商人、任务会以自己的编号写进存档。卸载模组、或新版还没有这个模组时：

- **4.1.6 及更早**：存档里有服务端不认识的物品、衣服、每日任务的商人或购买记录时，**整个存档都会被拒绝读取**。官方的办法是手改 `core.json` 的 `removeModItemsFromProfile`。
- **4.1.7、5.0 起**：服务端把这些内容收进 `disabledModdedContent`，装回模组后放回。管理器不去动它们。
- 不认识的任务由服务端自动删除，不认识的商人好感不影响读取。

管理器的做法：

1. 拿存档里的编号和目标版本的 `SPT_Data\database` 对照，不认识的就是模组内容。
2. 在 `user\mods` 和禁用目录的文件里找这些编号，认出是哪个模组、开着还是关着。编号在运行时才算出来的找不到，标「没找到来源」，默认不动。
3. 用户可以装回模组，或把内容移出存档。移出时，模组箱子里的普通物品连同配件用系统邮件寄回（保存一年）；身上的模组衣服换成默认；模组口袋和仓库换成自带的；移出的内容另存在备份旁边的 `<编号>.removed.txt`。

## 存档本身的问题

| 问题 | 判断 | 处理 |
|---|---|---|
| 找不到箱子 | 沿 `parentId` 找不到最外层容器，或互相装着 | 用系统邮件寄回 |
| 编号重复 | 两件物品 `_id` 相同 | 内容一样的去掉一份，不一样的换新编号 |
| 编号写错 | `_id` 不是 24 位十六进制 | 换新编号，里面物品的 `parentId` 跟着改 |
| 数量不对 | `StackObjectsCount` 是负数或不是数字 | 补成 1 |

## 写入前的保证

确认服务端已关闭 → 备份 → 在内存里改 → 核对等级、经验、任务、藏身处、技能、成就，并且物品件数分毫不差 → 再查一遍没有遗留问题 → 确认文件期间没被别人改过 → 写临时文件再改名。任何一步不对都不写入。
